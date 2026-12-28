//! Downloading a folder of a server, with all it holds. `sftp.exe` can bring a whole folder in one command, but it gives
//! every file the name the server has: Windows cannot hold them all (a colon, a question mark, two names that differ only
//! by case). The folder is read first, then brought in one command when its names suit this PC, file by file otherwise.
//! One item that cannot come does not cost the others: it is left out, and said at the end.

use super::{
    ops,
    sftp::{self, Session},
    work::Work,
};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

/// Folders inside one another, at most.
const DEEPEST: u32 = 64;

#[derive(Default)]
struct Plan {
    /// Folders to make, each after the one it is in.
    dirs: Vec<PathBuf>,
    files: Vec<File>,
    /// A name changes on its way to this PC: `sftp.exe` cannot be left to write the folder itself.
    renamed: bool,
}

struct File {
    remote: String,
    local: PathBuf,
    size: u64,
}

/// The names given so far in one folder of this PC.
#[derive(Default)]
struct Names(HashSet<String>);

impl Names {
    /// The name `name` gets here: one that Windows accepts, and that no other item of the folder has.
    fn place(&mut self, name: &str, dir: bool) -> String {
        let clean = ops::windows_name(name);
        (1..).map(|n| ops::numbered(&clean, n, dir)).find(|n| self.0.insert(n.to_uppercase().to_lowercase())).unwrap_or(clean)
    }
}

/// Does this error end the whole transfer? (the connection, a cancelled transfer, a full disk; not one item refused)
pub fn fatal(s: &mut Session, why: &str) -> bool {
    !s.alive() || [sftp::STOPPED, sftp::CLOSED, sftp::SLOW].contains(&why) || local_trouble(why)
}

/// What `sftp.exe` says when this PC cannot take what arrives (112: Windows' own word for a full disk).
fn local_trouble(why: &str) -> bool {
    why.starts_with("write local ") || why.starts_with("Couldn't write to ") || why.contains("No space left on device") || why.ends_with("(os error 112)")
}

/// Reads the folder `remote` and all it holds, and decides where each item goes under `local`.
fn survey(s: &mut Session, remote: &str, local: PathBuf, depth: u32, plan: &mut Plan, work: &Work) -> Result<(), String> {
    if depth > DEEPEST {
        return Err(sftp::TOO_DEEP.into());
    }
    let entries = s.list(remote)?;
    let mut names = Names::default();
    plan.dirs.push(local.clone());
    for e in entries {
        let (path, name) = (sftp::join(remote, &e.name), names.place(&e.name, e.dir));
        plan.renamed |= name != e.name;
        let to = local.join(name);
        if e.link {
            // never followed: it may lead anywhere on the server, back to this very folder too
            work.leave_out(&e.name);
        } else if !e.dir {
            plan.files.push(File { remote: path, local: to, size: e.size });
        } else if let Err(why) = survey(s, &path, to, depth + 1, plan, work) {
            if fatal(s, &why) {
                return Err(why);
            }
            work.leave_out(&e.name);
        }
    }
    Ok(())
}

/// Downloads the folder `remote` as `to`, which does not exist yet. What cannot come is noted in `work`. An error: nothing
/// useful arrived, and `to` may hold half of it (the caller removes it).
pub fn get(s: &mut Session, remote: &str, to: &Path, work: &Work) -> Result<(), String> {
    let mut plan = Plan::default();
    survey(s, remote, to.to_path_buf(), 0, &mut plan, work)?;
    if !plan.renamed {
        let said = s.get_all(remote, to)?;
        if let Some(why) = said.iter().find(|l| local_trouble(l)) {
            return Err(why.clone());
        }
        if said.is_empty() {
            return Ok(());
        }
        // (something was refused: what is missing is asked for again below, to know what and why)
    }
    for dir in &plan.dirs {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let (mut arrived, mut refused) = (0u64, None);
    for f in &plan.files {
        if std::fs::symlink_metadata(&f.local).is_ok_and(|m| m.is_file() && m.len() == f.size) {
            arrived += 1;
            continue;
        }
        let _ = std::fs::remove_file(&f.local);
        match s.get(&f.remote, &f.local) {
            Ok(()) => arrived += 1,
            Err(why) if fatal(s, &why) => return Err(why),
            Err(why) => {
                let _ = std::fs::remove_file(&f.local);
                work.leave_out(f.remote.rsplit('/').next().unwrap_or_default());
                refused.get_or_insert(why);
            }
        }
    }
    match refused {
        Some(why) if arrived == 0 => Err(why),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::sftp::tests::{scratch, test_server};

    #[test]
    fn every_item_gets_a_name_of_its_own() {
        let mut n = Names::default();
        let got: Vec<String> = ["Makefile", "makefile", "db 10:30.sql", "db 10_30.sql", "what?.txt", "a\\b", "con", "ÉTÉ", "été", "v1.2"]
            .iter()
            .map(|name| n.place(name, *name == "v1.2"))
            .collect();
        assert_eq!(got, ["Makefile", "makefile (2)", "db 10_30.sql", "db 10_30 (2).sql", "what_.txt", "a_b", "_con", "ÉTÉ", "été (2)", "v1.2"]);
        assert_eq!(n.place("V1.2", true), "V1.2 (2)");
    }

    #[test]
    fn what_stops_everything() {
        assert!(local_trouble("write local \"C:/x/a.part\": No space left on device"));
        assert!(!local_trouble("remote open \"/srv/secret\": Permission denied"));
        assert!(!local_trouble("download \"/srv/cur\": not a regular file"));
    }

    /// With the server program of Git, when it is there. On the disk of this PC, the characters U+F000 to U+F0FF are how
    /// that program keeps the names Windows refuses: it shows them as a server that has them would.
    #[test]
    fn a_folder_comes_with_all_that_can_come() {
        let Some(server) = test_server() else { return };
        let (dir, seen) = scratch("tree");
        let (there, here) = (dir.join("there"), dir.join("here"));
        for d in ["plain/in", "odd/what\u{F03F}", "linked"] {
            std::fs::create_dir_all(there.join(d)).unwrap();
        }
        std::fs::create_dir_all(&here).unwrap();
        for (f, text) in [
            ("plain/a.txt", "a"),
            ("plain/in/b é.txt", "bb"),
            ("plain/empty", ""),
            ("odd/db 10\u{F03A}30.sql", "sql"),
            ("odd/z.txt", "z"),
            ("odd/what\u{F03F}/deep.txt", "deep"),
            ("linked/a.txt", "a"),
            ("linked/z.txt", "zz"),
        ] {
            std::fs::write(there.join(f), text).unwrap();
        }
        // (a junction: any user may make one, and the server shows it as a link)
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(there.join("linked").join("cur")).arg(there.join("plain")).output();
        assert!(made.is_ok_and(|o| o.status.success()));
        let mut s = Session::open_direct(&server).unwrap();
        let at = |name: &str| format!("{seen}/there/{name}");
        let read = |p: &str| std::fs::read_to_string(here.join(p)).unwrap_or_else(|e| format!("{p}: {e}"));

        let work = Work::default();
        get(&mut s, &at("plain"), &here.join("plain"), &work).unwrap();
        assert_eq!((read("plain/a.txt"), read("plain/in/b é.txt"), read("plain/empty")), ("a".into(), "bb".into(), "".into()));
        assert_eq!(work.left_out().count, 0);

        get(&mut s, &at("odd"), &here.join("odd"), &work).unwrap();
        assert_eq!((read("odd/db 10_30.sql"), read("odd/z.txt"), read("odd/what_/deep.txt")), ("sql".into(), "z".into(), "deep".into()));
        assert_eq!(std::fs::read_dir(here.join("odd")).unwrap().count(), 3, "nothing under a cut name");
        assert_eq!(work.left_out().count, 0);

        get(&mut s, &at("linked"), &here.join("linked"), &work).unwrap();
        assert_eq!((read("linked/a.txt"), read("linked/z.txt")), ("a".into(), "zz".into()));
        assert!(std::fs::read_dir(here.join("linked").join("cur")).is_err(), "a link is not followed");
        assert_eq!((work.left_out().count, work.left_out().names), (1, vec!["cur".to_string()]));

        // a folder that is not there: an error, as for a file
        assert!(get(&mut s, &at("nowhere"), &here.join("nowhere"), &work).is_err());
        assert!(s.alive());
        drop(s);
        let _ = std::fs::remove_dir(there.join("linked").join("cur"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
