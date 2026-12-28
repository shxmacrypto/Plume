//! Project files (`.plumecut`, JSON). Media paths are saved relative to the project file, so a folder holding the
//! project and its clips can be moved or copied to another PC; the absolute path is kept too, as a fallback.
//! Writes go to a temporary file of a new name, flushed to the disk, then renamed over the old one: a crash, a failure
//! or a power cut never leaves half a project, and no other file is touched.

use crate::model::Project;
use std::{
    fs,
    io::{self, Write},
    path::{Component, Path, PathBuf},
};

pub const EXT: &str = "plumecut";

/// `target` written relative to the folder `base` ("..\Videos\clip.mp4"); None across drives.
pub fn relative(target: &Path, base: &Path) -> Option<PathBuf> {
    let t: Vec<Component> = target.components().collect();
    let b: Vec<Component> = base.components().collect();
    let same = |x: &Component, y: &Component| x.as_os_str().to_string_lossy().eq_ignore_ascii_case(&y.as_os_str().to_string_lossy());
    // same drive (the prefix) or no relative path
    if t.is_empty() || b.is_empty() || !same(&t[0], &b[0]) {
        return None;
    }
    let common = t.iter().zip(&b).take_while(|(x, y)| same(x, y)).count();
    let mut out = PathBuf::new();
    for _ in common..b.len() {
        out.push("..");
    }
    for c in &t[common..] {
        out.push(c.as_os_str());
    }
    Some(out)
}

/// Removes "." and "a\.." from a path without touching the disk.
pub fn tidy(p: &Path) -> PathBuf {
    let mut out: Vec<Component> = Vec::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir if matches!(out.last(), Some(Component::Normal(_))) => {
                out.pop();
            }
            c => out.push(c),
        }
    }
    out.iter().map(|c| c.as_os_str()).collect()
}

/// The project as JSON, its media paths made relative to `file`'s folder.
pub fn to_json(p: &Project, file: &Path) -> String {
    let mut p = p.clone();
    let dir = file.parent().unwrap_or(Path::new(""));
    for m in &mut p.media {
        // (a file not found keeps the place it was last at: the project may come back to where that is right)
        if !m.missing || m.abs.is_empty() {
            m.abs = m.path.to_string_lossy().into_owned();
        }
        m.rel = relative(&m.path, dir).map(|r| r.to_string_lossy().into_owned()).unwrap_or_default();
    }
    serde_json::to_string_pretty(&p).unwrap_or_default()
}

/// A media path from a project file may be opened: on a drive (or relative), or on the very share / device path
/// the project lies on. Probing `\\server\share\…` would make Windows connect to that server (and offer the
/// user's sign-in to it) just because a project someone sent was opened.
fn trusted(path: &Path, dir: &Path) -> bool {
    use std::path::Prefix;
    fn prefix(p: &Path) -> Option<std::path::PrefixComponent<'_>> {
        match p.components().next() {
            Some(Component::Prefix(x)) => Some(x),
            _ => None,
        }
    }
    match prefix(path) {
        None => true,
        Some(x) if matches!(x.kind(), Prefix::Disk(_)) => true,
        Some(x) => prefix(dir).is_some_and(|d| d.as_os_str().eq_ignore_ascii_case(x.as_os_str())),
    }
}

/// A project from its JSON; media found next to the project first, then where they were.
pub fn from_json(json: &str, file: &Path) -> Result<Project, String> {
    let mut p: Project = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let dir = file.parent().unwrap_or(Path::new(""));
    for m in &mut p.media {
        let rel = (!m.rel.is_empty()).then(|| tidy(&dir.join(&m.rel)));
        let abs = (!m.abs.is_empty()).then(|| PathBuf::from(&m.abs));
        // a path that may not be opened is never probed either: it stays as written, marked missing
        let ok = |p: &PathBuf| trusted(p, dir) && p.is_file();
        m.path = match (rel, abs) {
            (Some(r), _) if ok(&r) => r,
            (_, Some(a)) if ok(&a) => a,
            (Some(r), _) => r,
            (None, Some(a)) => a,
            (None, None) => PathBuf::new(),
        };
        m.missing = !ok(&m.path);
    }
    if p.fps == 0 {
        p.fps = 30;
    }
    if p.aspect[0] == 0 || p.aspect[1] == 0 {
        p.aspect = [16, 9];
    }
    let max = p.media.iter().map(|m| m.id).chain(p.tracks.iter().map(|t| t.id)).chain(p.tracks.iter().flat_map(|t| t.clips.iter().map(|c| c.id))).max();
    p.next_id = p.next_id.max(max.unwrap_or(0) + 1);
    Ok(p)
}

/// A missing file `other`, now that `was` is found again at `now`: in the same place compared with it (a folder moved
/// whole), or in the same folder.
pub fn beside(was: &crate::model::Media, now: &Path, other: &crate::model::Media) -> Option<PathBuf> {
    let name = other.path.file_name()?;
    let dir = now.parent()?;
    let same = was.path.parent().and_then(|d| relative(&other.path, d)).map(|r| tidy(&dir.join(r)));
    same.into_iter().chain([dir.join(name)]).find(|p| p.is_file())
}

/// A new empty file beside `file`, to be written whole before it takes `file`'s place: "~name.<pid>-<n>.plume-tmp",
/// made with `create_new`, so a file already there (whatever its name) is never written over.
fn temp_beside(file: &Path) -> io::Result<(PathBuf, fs::File)> {
    let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    for n in 0..100 {
        let t = file.with_file_name(format!("~{name}.{}-{n}.plume-tmp", std::process::id()));
        match fs::OpenOptions::new().write(true).create_new(true).open(&t) {
            Ok(f) => return Ok((t, f)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("no free name"))
}

/// Writes the project: a failure leaves the file as it was, and nothing behind. It is on the disk before it takes the
/// file's place: after a power cut there is the project of before or the new one, whole.
pub fn save(p: &Project, file: &Path) -> io::Result<()> {
    if let Some(d) = file.parent() {
        fs::create_dir_all(d)?;
    }
    let (tmp, mut out) = temp_beside(file)?;
    let written = out.write_all(to_json(p, file).as_bytes()).and_then(|_| out.sync_all());
    drop(out);
    written.and_then(|_| fs::rename(&tmp, file)).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

/// Reads a project and looks for its files: on a network disk that is off it takes long, never on the window's thread.
pub fn load(file: &Path) -> Result<Project, String> {
    #[cfg(feature = "test-hook")]
    slow(file);
    let text = fs::read_to_string(file).map_err(|e| e.to_string())?;
    from_json(&text, file)
}

/// A made-up disk that takes its time: what lies in a folder named "slow disk" is read after PLUME_CUT_TEST_SLOW ms.
#[cfg(feature = "test-hook")]
fn slow(file: &Path) {
    if let Some(ms) = std::env::var("PLUME_CUT_TEST_SLOW").ok().and_then(|v| v.parse().ok())
        && file.components().any(|c| c.as_os_str() == "slow disk")
    {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
}

/// What the start screen says of a project.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub name: String,
    /// "1:05"; empty when the file cannot be read.
    pub length: String,
    pub date: Option<std::time::SystemTime>,
}

/// The card of a project; None: it is not there (any more). It asks the disk: not on the window's thread.
pub fn card(file: &Path) -> Option<Card> {
    let read = load(file);
    let about = fs::metadata(file).ok().filter(|m| m.is_file())?;
    let (name, length) = match read {
        Ok(p) => (p.name.clone(), crate::model::clock(p.duration() as f64 / p.fps())),
        Err(_) => (stem(file), String::new()),
    };
    Some(Card { name, length, date: about.modified().ok() })
}

/// "Trip" for `Trip.plumecut`.
pub fn stem(file: &Path) -> String {
    file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The folder new projects go to: Documents\Plume Cut (PLUME_CUT_PROJECTS for tests).
pub fn projects_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("PLUME_CUT_PROJECTS") {
        return PathBuf::from(d);
    }
    crate::settings::known_folder(&windows::Win32::UI::Shell::FOLDERID_Documents, "Documents").join("Plume Cut")
}

/// "Project 1.plumecut", "Project 2.plumecut"… the first free name, taken by creating it.
pub fn new_file(dir: &Path, base: &str) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    for n in 1..100_000 {
        let p = dir.join(format!("{base} {n}.{EXT}"));
        match fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(_) => return Ok(p),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("no free name"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Media, MediaKind};

    /// A save goes through a temporary file of a new name: files beside the project are never touched, and a save
    /// that fails keeps the project as it was, with nothing left behind.
    #[test]
    fn saving_touches_no_other_file_and_a_failure_keeps_the_old_project() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("plume-cut-save-tmp-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.plumecut");
        let mine = [dir.join("a.plumecut.tmp"), dir.join(format!("~a.plumecut.{}-0.plume-tmp", std::process::id()))];
        for m in &mine {
            fs::write(m, b"someone's file").unwrap();
        }
        save(&Project::default(), &f).unwrap();
        for m in &mine {
            assert_eq!(fs::read(m).unwrap(), b"someone's file");
        }
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 3);
        // held by another program without sharing: the save fails, the old project stays whole
        let old = fs::read(&f).unwrap();
        let held = fs::OpenOptions::new().read(true).share_mode(0).open(&f).unwrap();
        assert!(save(&Project { name: "other".into(), ..Project::default() }, &f).is_err());
        drop(held);
        assert_eq!(fs::read(&f).unwrap(), old);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 3);
        let _ = fs::remove_dir_all(&dir);
    }

    /// Whole on the disk before it replaces the project (read from the code: a flush cannot be watched).
    #[test]
    fn a_project_reaches_the_disk_before_it_takes_the_place_of_the_old_one() {
        let src = include_str!("project.rs");
        let body = &src[src.find("pub fn save(").unwrap()..];
        let body = &body[..body.find("\n}").unwrap()];
        let (flushed, closed, renamed) = (body.find(".sync_all()"), body.find("drop(out)"), body.find("fs::rename("));
        assert!(flushed.expect("sync_all") < closed.expect("closed") && closed < renamed, "{body}");
    }

    /// A project worked on while its files are missing (on another PC) keeps the place they were at: back on the first
    /// one, in any folder, they are found.
    #[test]
    fn missing_files_keep_the_place_they_were_at() {
        let root = std::env::temp_dir().join(format!("plume-cut-abs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for d in ["videos", "documents\\cut", "elsewhere", "downloads"] {
            fs::create_dir_all(root.join(d)).unwrap();
        }
        let clip = root.join("videos").join("clip.mp4");
        fs::write(&clip, b"x").unwrap();
        let mut p = Project::default();
        p.media.push(Media { id: 1, kind: MediaKind::Video, duration: 1.0, path: clip.clone(), ..Media::default() });
        let first = root.join("documents\\cut").join("a.plumecut");
        save(&p, &first).unwrap();
        // the other PC: the file is not there; the project is changed and saved
        fs::rename(&clip, root.join("away.mp4")).unwrap();
        let there = root.join("elsewhere").join("a.plumecut");
        fs::copy(&first, &there).unwrap();
        let mut p = load(&there).unwrap();
        assert!(p.media[0].missing);
        p.name = "changed".into();
        save(&p, &there).unwrap();
        save(&load(&there).unwrap(), &there).unwrap();
        // back
        fs::rename(root.join("away.mp4"), &clip).unwrap();
        let back = root.join("downloads").join("a.plumecut");
        fs::copy(&there, &back).unwrap();
        let p = load(&back).unwrap();
        assert_eq!((p.name.as_str(), p.media[0].missing, &p.media[0].path), ("changed", false, &clip));
        let _ = fs::remove_dir_all(&root);
    }

    /// The card of a project on the start screen: its name and length; a damaged one by its file's name; none when it is
    /// gone.
    #[test]
    fn a_project_gone_has_no_card() {
        let root = std::env::temp_dir().join(format!("plume-cut-card-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let mut p = crate::model::tests::sample();
        p.append(100).unwrap();
        p.name = "Trip".into();
        let f = root.join("a.plumecut");
        save(&p, &f).unwrap();
        let c = card(&f).unwrap();
        assert_eq!((c.name.as_str(), c.length.as_str(), c.date.is_some()), ("Trip", "0:10", true));
        fs::write(&f, b"{").unwrap();
        assert_eq!(card(&f).map(|c| (c.name, c.length)), Some(("a".into(), String::new())));
        fs::remove_file(&f).unwrap();
        assert_eq!(card(&f), None);
        assert_eq!(card(&root), None, "a folder is no project");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn relative_paths() {
        let r = relative(Path::new(r"C:\Users\a\Videos\clip.mp4"), Path::new(r"C:\Users\a\Documents\Plume Cut")).unwrap();
        assert_eq!(r, PathBuf::from(r"..\..\Videos\clip.mp4"));
        assert_eq!(relative(Path::new(r"C:\p\x\c.mp4"), Path::new(r"c:\P")).unwrap(), PathBuf::from(r"x\c.mp4"));
        assert!(relative(Path::new(r"D:\c.mp4"), Path::new(r"C:\p")).is_none());
        assert_eq!(tidy(Path::new(r"C:\a\b\..\.\c.mp4")), PathBuf::from(r"C:\a\c.mp4"));
    }

    #[test]
    fn save_load_and_move_the_folder() {
        let root = std::env::temp_dir().join(format!("plume-cut-proj-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (a, b) = (root.join("one"), root.join("two"));
        fs::create_dir_all(a.join("media")).unwrap();
        fs::write(a.join("media").join("clip.mp4"), b"x").unwrap();
        let mut p = crate::model::tests::sample();
        p.media.truncate(1);
        p.media[0] = Media { id: 100, kind: MediaKind::Video, duration: 10.0, path: a.join("media").join("clip.mp4"), ..Media::default() };
        let c = p.append(100).unwrap();
        p.split(100, None);
        p.name = "Trip".into();
        let file = a.join("Trip.plumecut");
        save(&p, &file).unwrap();
        let back = load(&file).unwrap();
        assert_eq!(back.media[0].rel, r"media\clip.mp4");
        assert_eq!(back.media[0].path, a.join("media").join("clip.mp4"));
        assert!(!back.media[0].missing);
        assert_eq!(back.tracks, p.tracks);
        assert_eq!(back.clip(c), p.clip(c));
        // the whole folder moved: the clip is found next to the project
        fs::rename(&a, &b).unwrap();
        let moved = load(&b.join("Trip.plumecut")).unwrap();
        assert_eq!(moved.media[0].path, b.join("media").join("clip.mp4"));
        assert!(!moved.media[0].missing);
        // gone everywhere: still opens, marked missing
        fs::remove_file(b.join("media").join("clip.mp4")).unwrap();
        assert!(load(&b.join("Trip.plumecut")).unwrap().media[0].missing);
        // ids keep growing after a load
        let mut m = moved.clone();
        assert!(m.new_id() > c);
        // a new name never replaces a file
        let f1 = new_file(&root, "Project").unwrap();
        let f2 = new_file(&root, "Project").unwrap();
        assert_ne!(f1, f2);
        let _ = fs::remove_dir_all(&root);
    }

    /// A folder of clips moved: once one is shown, the others are found where they are beside it.
    #[test]
    fn the_other_files_are_found_beside_the_first() {
        let root = std::env::temp_dir().join(format!("plume-cut-beside-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("new").join("sound")).unwrap();
        for f in [r"new\a.mp4", r"new\b.mp4", r"new\sound\c.mp3", r"new\flat.wav"] {
            fs::write(root.join(f), b"x").unwrap();
        }
        let at = |p: &str| Media { path: root.join("old").join(p), missing: true, ..Media::default() };
        let (was, now) = (at("a.mp4"), root.join("new").join("a.mp4"));
        assert_eq!(beside(&was, &now, &at("b.mp4")), Some(root.join("new").join("b.mp4")));
        assert_eq!(beside(&was, &now, &at(r"sound\c.mp3")), Some(root.join("new").join("sound").join("c.mp3")));
        assert_eq!(beside(&was, &now, &at(r"elsewhere\flat.wav")), Some(root.join("new").join("flat.wav")));
        assert_eq!(beside(&was, &now, &at("gone.mp4")), None);
        let _ = fs::remove_dir_all(&root);
    }

    /// K1: a project's media on a network share or a device path (`\\server\share\…`, `\\?\…`, `\\.\…`) are not
    /// opened unless the project itself lies there: marked missing, never probed.
    #[test]
    fn foreign_shares_and_device_paths_are_not_opened() {
        let root = std::env::temp_dir().join(format!("plume-cut-unc-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let clip = root.join("clip.mp4");
        fs::write(&clip, b"x").unwrap();
        let verbatim = format!(r"\\?\{}", clip.display());
        let device = format!(r"\\.\{}", clip.display());
        let json = serde_json::json!({
            "name": "x",
            "media": [
                {"id": 1, "kind": "video", "abs": verbatim, "rel": ""},
                {"id": 2, "kind": "video", "abs": "", "rel": device},
                {"id": 3, "kind": "video", "abs": clip.display().to_string(), "rel": ""},
            ]
        })
        .to_string();
        let p = from_json(&json, &root.join("p.plumecut")).unwrap();
        assert!(p.media[0].missing, "a \\\\?\\ path from the project was opened");
        assert!(p.media[1].missing, "a \\\\.\\ path from the project was opened");
        assert!(!p.media[2].missing);
        // allowed when the project lies on that same share or device path
        assert!(trusted(Path::new(r"\\srv\share\v\a.mp4"), Path::new(r"\\SRV\Share\projects")));
        assert!(!trusted(Path::new(r"\\other\share\a.mp4"), Path::new(r"\\srv\share\projects")));
        assert!(!trusted(Path::new(r"\\srv\share\a.mp4"), Path::new(r"C:\projects")));
        assert!(trusted(Path::new(r"D:\v\a.mp4"), Path::new(r"C:\projects")));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn old_or_partial_files_open() {
        let p = from_json(r#"{"name":"x","tracks":[{"id":1,"kind":"video","clips":[{"id":5,"start":3,"len":9}]}]}"#, Path::new(r"C:\p\x.plumecut")).unwrap();
        assert_eq!(p.fps, 30);
        assert_eq!(p.aspect, [16, 9]);
        assert_eq!(p.clip(5).unwrap().speed, 1.0);
        assert!(p.next_id > 5);
        assert!(from_json("nope", Path::new("x")).is_err());
    }

    /// K2: a project saved before tracks could be added or removed opens as it was; tracks added and removed in it
    /// are saved and come back the same, with ids that never clash.
    #[test]
    fn tracks_of_before_and_tracks_by_hand_are_kept() {
        use crate::model::TrackKind;
        let old = r#"{"version":1,"name":"Old","fps":30,"aspect":[16,9],"media":[],"next_id":7,"duck":false,"tracks":[
            {"id":1,"kind":"text","muted":false,"hidden":false,"clips":[]},
            {"id":2,"kind":"overlay","muted":false,"hidden":false,"clips":[]},
            {"id":3,"kind":"video","muted":false,"hidden":false,"clips":[]},
            {"id":4,"kind":"audio","muted":false,"hidden":false,"clips":[]},
            {"id":5,"kind":"music","muted":true,"hidden":false,"clips":[{"id":6,"start":0,"len":30}]}]}"#;
        let root = std::env::temp_dir().join(format!("plume-cut-tracks-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let file = root.join("Old.plumecut");
        let mut p = from_json(old, &file).unwrap();
        let kinds: Vec<TrackKind> = p.tracks.iter().map(|t| t.kind).collect();
        assert_eq!(kinds, [TrackKind::Text, TrackKind::Overlay, TrackKind::Video, TrackKind::Audio, TrackKind::Music]);
        assert_eq!((p.tracks[4].id, p.tracks[4].muted, p.clip(6).map(|c| c.len)), (5, true, Some(30)));
        let t = p.add_track(TrackKind::Overlay).unwrap();
        assert!(p.tracks[t].id > 6);
        p.remove_track(p.first_track(TrackKind::Text).unwrap()).unwrap();
        save(&p, &file).unwrap();
        let back = load(&file).unwrap();
        assert_eq!(back.tracks, p.tracks);
        let mut back = back;
        let u = back.add_track(TrackKind::Audio).unwrap();
        assert!(back.tracks.iter().filter(|x| x.id == back.tracks[u].id).count() == 1);
        let _ = fs::remove_dir_all(&root);
    }
}
