//! Renaming several items at once (F2 on a selection): one name with a number, or a text replaced by another, with the
//! new names shown before anything changes. The extensions of files stay. Nothing is ever overwritten: a name already
//! taken stops the button, and a rename that fails half way puts the first ones back.

use crate::shell::{ops, wide};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};
use windows::{
    Win32::Storage::FileSystem::{MOVE_FILE_FLAGS, MoveFileExW},
    core::PCWSTR,
};

/// How the new names are made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Way {
    /// One name, then a number: "Iceland 01.jpg", "Iceland 02.jpg"…
    #[default]
    Number,
    /// A piece of each name replaced by another.
    Replace,
}

/// Why a new name cannot be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    Taken,
    Bad,
}

pub struct Batch {
    pub way: Way,
    /// The fields: the name; what is looked for; what replaces it.
    pub text: [String; 3],
    pub items: Vec<(PathBuf, bool)>,
    /// The names (lower case) of the other items of these folders.
    others: HashSet<(PathBuf, String)>,
    /// The new names, in the order of `items`.
    pub plan: Vec<(String, Option<Problem>)>,
    /// First line of the list of names.
    pub scroll: f32,
}

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The name without its extension, and the extension with its dot (none for a folder).
fn split(name: &str, dir: bool) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if !dir && i > 0 && i + 1 < name.len() => name.split_at(i),
        _ => (name, ""),
    }
}

/// `find` replaced by `with` wherever it is in `s`, whatever the case.
fn replace(s: &str, find: &str, with: &str) -> String {
    let find: Vec<char> = find.chars().flat_map(char::to_lowercase).collect();
    if find.is_empty() {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        // (as many letters of `s` as it takes to make `find`)
        let (mut k, mut n) = (0, 0);
        while k < find.len() && i + n < chars.len() {
            let low: Vec<char> = chars[i + n].to_lowercase().collect();
            if find[k..].starts_with(&low) {
                k += low.len();
                n += 1;
            } else {
                break;
            }
        }
        if k == find.len() {
            out.push_str(with);
            i += n;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

impl Batch {
    pub fn new(items: Vec<(PathBuf, bool)>) -> Batch {
        let mine: HashSet<&Path> = items.iter().map(|(p, _)| p.as_path()).collect();
        let dirs: HashSet<PathBuf> = items.iter().filter_map(|(p, _)| p.parent().map(Path::to_path_buf)).collect();
        let mut others = HashSet::new();
        for d in &dirs {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                if !mine.contains(e.path().as_path()) {
                    others.insert((d.clone(), e.file_name().to_string_lossy().to_lowercase()));
                }
            }
        }
        // the name proposed: what the first one is called
        let first = items.first().map(|(p, dir)| split(&name_of(p), *dir).0.to_string()).unwrap_or_default();
        let mut b = Batch { way: Way::Number, text: [first, String::new(), String::new()], items, others, plan: vec![], scroll: 0.0 };
        b.update();
        b
    }

    /// Makes the new names again (a field or the way changed).
    pub fn update(&mut self) {
        let width = self.items.len().to_string().len();
        let mut seen: HashSet<(PathBuf, String)> = HashSet::with_capacity(self.items.len());
        self.plan = self
            .items
            .iter()
            .enumerate()
            .map(|(i, (p, dir))| {
                let old = name_of(p);
                let (stem, ext) = split(&old, *dir);
                let new = match self.way {
                    Way::Number => format!("{} {:0width$}{ext}", self.text[0].trim(), i + 1).trim_start().to_string(),
                    Way::Replace => format!("{}{ext}", replace(stem, &self.text[1], &self.text[2])).trim().to_string(),
                };
                let key = (p.parent().map(Path::to_path_buf).unwrap_or_default(), new.to_lowercase());
                let problem = if !ops::valid_name(&new) || new == ext {
                    Some(Problem::Bad)
                } else if self.others.contains(&key) || seen.contains(&key) {
                    Some(Problem::Taken)
                } else {
                    None
                };
                seen.insert(key);
                (new, problem)
            })
            .collect();
    }

    pub fn old(&self, i: usize) -> String {
        name_of(&self.items[i].0)
    }

    /// The items whose name changes: (where it is, its new name).
    pub fn moves(&self) -> Vec<(PathBuf, String)> {
        self.items.iter().zip(&self.plan).filter(|((p, _), (new, _))| name_of(p) != *new).map(|((p, _), (new, _))| (p.clone(), new.clone())).collect()
    }

    pub fn problems(&self) -> usize {
        self.plan.iter().filter(|p| p.1.is_some()).count()
    }

    /// Every name can be used and at least one changes.
    pub fn ready(&self) -> bool {
        self.problems() == 0 && !self.moves().is_empty()
    }
}

/// Renames without ever overwriting: Windows refuses a name that exists.
fn rename(from: &Path, to: &Path) -> bool {
    let (a, b) = (wide(from), wide(to));
    unsafe { MoveFileExW(PCWSTR(a.as_ptr()), PCWSTR(b.as_ptr()), MOVE_FILE_FLAGS(0)) }.is_ok()
}

/// Renames each item. All or nothing: at the first refusal, those already renamed get their names back and the name
/// refused is returned. Items may take each other's names (1 → 2, 2 → 3): they then go through a temporary name.
pub fn run(moves: &[(PathBuf, String)]) -> Result<Vec<(PathBuf, String)>, String> {
    let low = |p: &Path| p.to_string_lossy().to_lowercase();
    let old: HashSet<String> = moves.iter().map(|(p, _)| low(p)).collect();
    let crossed = moves.iter().any(|(p, new)| {
        let to = low(&p.with_file_name(new));
        to != low(p) && old.contains(&to)
    });
    let mut done: Vec<(PathBuf, PathBuf)> = vec![];
    let undo = |done: &[(PathBuf, PathBuf)]| {
        for (from, to) in done.iter().rev() {
            rename(to, from);
        }
    };
    let mut at: Vec<PathBuf> = moves.iter().map(|m| m.0.clone()).collect();
    if crossed {
        for (i, p) in at.iter_mut().enumerate() {
            let tmp = p.with_file_name(format!("~plume-rename-{}-{i}", std::process::id()));
            if !rename(p, &tmp) {
                undo(&done);
                return Err(name_of(p));
            }
            done.push((p.clone(), tmp.clone()));
            *p = tmp;
        }
    }
    for (p, (first, new)) in at.iter().zip(moves) {
        let to = first.with_file_name(new);
        if !rename(p, &to) {
            undo(&done);
            return Err(name_of(first));
        }
        done.push((p.clone(), to));
    }
    Ok(moves.iter().map(|(p, new)| (p.with_file_name(new), name_of(p))).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(tag: &str, files: &[&str]) -> PathBuf {
        let d = std::env::temp_dir().join(format!("fex-names-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        for f in files {
            std::fs::write(d.join(f), f.as_bytes()).unwrap();
        }
        d
    }
    fn batch(d: &Path, files: &[&str]) -> Batch {
        Batch::new(files.iter().map(|f| (d.join(f), false)).collect())
    }
    fn news(b: &Batch) -> Vec<&str> {
        b.plan.iter().map(|p| p.0.as_str()).collect()
    }
    fn read(d: &Path, f: &str) -> String {
        std::fs::read_to_string(d.join(f)).unwrap_or_default()
    }

    #[test]
    fn numbers_and_replacements() {
        let d = folder("plan", &["IMG_1.JPG", "img_2.jpg", "notes.txt", "Trip 2.jpg"]);
        let mut b = batch(&d, &["IMG_1.JPG", "img_2.jpg"]);
        b.text[0] = "Trip".into();
        b.update();
        // the extension stays as it was written; a name of the folder is never taken
        assert_eq!(news(&b), ["Trip 1.JPG", "Trip 2.jpg"]);
        assert_eq!((b.plan[0].1, b.plan[1].1, b.ready()), (None, Some(Problem::Taken), false));
        b.way = Way::Replace;
        (b.text[1], b.text[2]) = ("img".into(), "photo".into());
        b.update();
        assert_eq!(news(&b), ["photo_1.JPG", "photo_2.jpg"]);
        assert!(b.ready());
        // an extension is not a place to replace, a name that would vanish is refused
        (b.text[1], b.text[2]) = ("jpg".into(), "x".into());
        b.update();
        assert!(b.moves().is_empty() && !b.ready());
        (b.text[1], b.text[2]) = ("img_1".into(), String::new());
        b.update();
        assert_eq!(b.plan[0].1, Some(Problem::Bad));
        (b.text[1], b.text[2]) = ("_".into(), "?".into());
        b.update();
        assert_eq!(b.problems(), 2);
        // ten items and more: numbers of the same width, so that they stay in order
        let many = Batch::new((0..12).map(|i| (d.join(format!("a{i}")), false)).collect());
        assert_eq!((many.plan[0].0.as_str(), many.plan[11].0.as_str()), ("a0 01", "a0 12"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn text_is_replaced_whatever_the_case() {
        assert_eq!(replace("Été ÉTÉ été", "été", "hiver"), "hiver hiver hiver");
        assert_eq!(replace("aaa", "aa", "b"), "ba");
        assert_eq!(replace("abc", "", "x"), "abc");
        assert_eq!(replace("ab", "abc", "x"), "ab");
        assert_eq!(split("a.tar.gz", false), ("a.tar", ".gz"));
        assert_eq!(split("v1.2", true), ("v1.2", ""));
        assert_eq!(split(".gitignore", false), (".gitignore", ""));
    }

    #[test]
    fn items_may_take_each_others_names() {
        let d = folder("cross", &["p 1.txt", "p 2.txt", "p 3.txt"]);
        // 1 → 2, 2 → 3, 3 → 1
        let moves: Vec<(PathBuf, String)> =
            [("p 1.txt", "p 2.txt"), ("p 2.txt", "p 3.txt"), ("p 3.txt", "p 1.txt")].map(|(a, b)| (d.join(a), b.to_string())).into();
        let done = run(&moves).unwrap();
        assert_eq!((read(&d, "p 1.txt"), read(&d, "p 2.txt"), read(&d, "p 3.txt")), ("p 3.txt".into(), "p 1.txt".into(), "p 2.txt".into()));
        assert_eq!(done[0], (d.join("p 2.txt"), "p 1.txt".to_string()));
        // and back (Ctrl+Z)
        run(&done).unwrap();
        assert_eq!(read(&d, "p 1.txt"), "p 1.txt");
        // only the case changes
        run(&[(d.join("p 1.txt"), "P 1.txt".into())]).unwrap();
        assert!(std::fs::read_dir(&d).unwrap().flatten().any(|e| e.file_name() == "P 1.txt"));
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 3);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_refusal_puts_everything_back_and_nothing_is_overwritten() {
        let d = folder("refuse", &["a.txt", "b.txt", "kept.txt"]);
        let err = run(&[(d.join("a.txt"), "new.txt".into()), (d.join("b.txt"), "kept.txt".into())]).unwrap_err();
        assert_eq!(err, "b.txt");
        assert_eq!((read(&d, "a.txt"), read(&d, "b.txt"), read(&d, "kept.txt")), ("a.txt".into(), "b.txt".into(), "kept.txt".into()));
        assert!(!d.join("new.txt").exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}
