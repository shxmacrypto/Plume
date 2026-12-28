//! The copy kept of a document whose changes are not saved: written every minute in the data folder, away from the
//! window, deleted once the document is saved or left on purpose. If Plume Create or Windows stops before that, the
//! next start offers it.

use crate::engine::{doc::Doc, project};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread::JoinHandle,
};

pub fn dir() -> PathBuf {
    crate::settings::data_dir().join("Recovery")
}

/// What is written beside a copy (same name, ".json"): what it is a copy of.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Note {
    pub name: String,
    /// The project it was opened from or saved to.
    pub path: Option<PathBuf>,
    /// When it was written, local time: year, month, day, hour, minute.
    pub at: [u16; 5],
}

/// A copy found at the start.
#[derive(Clone, Debug, PartialEq)]
pub struct Copy {
    pub file: PathBuf,
    pub note: Note,
}

impl Copy {
    /// The project the document belongs to, unless it was changed after the copy: saving must not write over that.
    pub fn home(&self) -> Option<PathBuf> {
        let p = self.note.path.clone()?;
        let when = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        (when(&p)? <= when(&self.file)?).then_some(p)
    }
    pub fn delete(&self) {
        delete(&self.file);
    }
}

fn delete(file: &Path) {
    let _ = std::fs::remove_file(file);
    let _ = std::fs::remove_file(file.with_extension("json"));
}

/// The copies in `dir`, newest first. What a stopped write left half done is cleaned.
pub fn list(dir: &Path) -> Vec<Copy> {
    let mut out = vec![];
    for p in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
        match p.extension().and_then(|e| e.to_str()) {
            Some("plume-tmp") => {
                let _ = std::fs::remove_file(&p);
            }
            Some("json") if !p.with_extension(project::EXT).exists() => {
                let _ = std::fs::remove_file(&p);
            }
            Some(e) if e == project::EXT => {
                let note = std::fs::read_to_string(p.with_extension("json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
                out.push(Copy { file: p, note });
            }
            _ => {}
        }
    }
    out.sort_by_key(|c| std::cmp::Reverse(std::fs::metadata(&c.file).and_then(|m| m.modified()).ok()));
    out
}

/// The copy of the document in the window.
#[derive(Default)]
pub struct Keeper {
    /// Its file, once one was asked for.
    file: Option<PathBuf>,
    /// False once the copy is no longer wanted: a write that ends after that leaves nothing.
    wanted: Arc<Mutex<bool>>,
    /// The version of the document (`App::ver`) last given to be written.
    ver: u64,
    job: Option<JoinHandle<bool>>,
}

impl Keeper {
    /// Writes a copy of `doc` (its version is `ver`) unless that version is already kept or a write is still going on.
    /// True when there is nothing more to do for this version.
    pub fn keep(&mut self, doc: &Doc, ver: u64, name: &str, path: Option<&Path>) -> bool {
        if let Some(job) = self.job.take_if(|j| j.is_finished())
            && !job.join().unwrap_or(false)
        {
            // it could not be written (disk full…): asked again
            self.ver = 0;
        }
        if self.job.is_some() {
            return false;
        }
        if self.file.is_some() && self.ver == ver {
            return true;
        }
        let file = self.file.get_or_insert_with(new_file).clone();
        *self.wanted.lock().unwrap() = true;
        self.ver = ver;
        let wanted = self.wanted.clone();
        let doc = doc.clone();
        let note = Note { name: name.into(), path: path.map(Path::to_path_buf), at: now() };
        self.job = Some(std::thread::spawn(move || write(&doc, &note, &file, &wanted).is_ok()));
        true
    }

    /// The document is saved, or left on purpose: its copy goes, even one being written.
    pub fn forget(&mut self) {
        {
            let mut w = self.wanted.lock().unwrap();
            *w = false;
            if let Some(f) = self.file.take() {
                delete(&f);
            }
        }
        self.wanted = Arc::default();
        self.job = None;
        self.ver = 0;
    }

    /// A copy offered at the start is now the document in the window: it stays its copy.
    pub fn adopt(&mut self, file: PathBuf, ver: u64) {
        self.forget();
        *self.wanted.lock().unwrap() = true;
        self.file = Some(file);
        self.ver = ver;
    }

    /// Waits for the copy being written (Windows is about to stop the app).
    pub fn wait(&mut self) {
        if let Some(j) = self.job.take()
            && !j.join().unwrap_or(false)
        {
            self.ver = 0;
        }
    }

    #[cfg(feature = "test-hook")]
    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }
}

/// A new name in the folder: the time (so that names sort) and the process.
fn new_file() -> PathBuf {
    let ms = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_millis());
    dir().join(format!("{ms}-{}.{}", std::process::id(), project::EXT))
}

fn now() -> [u16; 5] {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    [t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute]
}

/// Written beside, then put in place at once: the copy before stays whole if this one fails.
fn write(doc: &Doc, note: &Note, file: &Path, wanted: &Mutex<bool>) -> std::io::Result<()> {
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d)?;
    }
    let (tmp, beside) = (file.with_extension("plume-tmp"), file.with_extension("json"));
    // (both on the disk before the lock is taken: the window waits for it in `forget`, and a slow disk takes its time)
    let written = project::write_through(&tmp, project::to_string(doc).as_bytes())
        .and_then(|()| project::write_through(&beside, serde_json::to_string(note)?.as_bytes()));
    let w = wanted.lock().unwrap();
    if !*w {
        // (left meanwhile: the copy before and its note are already gone)
        let _ = std::fs::remove_file(&beside);
        return std::fs::remove_file(&tmp);
    }
    let r = written.and_then(|()| std::fs::rename(&tmp, file));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{
        doc::{ImageL, Kind, Layer, Xf},
        img::Img,
    };

    fn doc(side: u32, shade: u8) -> Doc {
        let mut d = Doc::new(side, side);
        let id = d.id();
        let s = side as f32;
        d.layers.push(Layer::new(
            id,
            "Photo",
            Xf::new(s / 2.0, s / 2.0, s, s),
            Kind::Image(ImageL { px: Arc::new(Img::filled(side, side, [shade, 9, 9, 255])), key: 0 }),
        ));
        d
    }

    fn shade(file: &Path) -> u8 {
        project::load(file).unwrap().0.layers[0].image().unwrap().get(0, 0)[0]
    }

    /// One test: the folder is a setting of the whole process.
    #[test]
    fn a_copy_is_kept_while_the_changes_are_not_saved_and_goes_once_they_are() {
        let data = std::env::temp_dir().join(format!("plume-create-recovery-{}", std::process::id()));
        let d = data.join("Recovery");
        std::fs::create_dir_all(&d).unwrap();
        let mut k = Keeper { file: Some(d.join("1-1.plumecreate")), ..Keeper::default() };
        let origin = data.join("design.plumecreate");
        project::save(&doc(8, 1), &origin).unwrap();
        // the first copy, then one of the next version in its place
        assert!(k.keep(&doc(8, 40), 5, "Design", Some(&origin)));
        k.wait();
        let l = list(&d);
        assert_eq!((l.len(), l[0].note.name.as_str(), shade(&l[0].file)), (1, "Design", 40));
        assert!(l[0].note.at[0] >= 2026);
        assert_eq!(l[0].home().as_deref(), Some(origin.as_path()));
        assert!(k.keep(&doc(8, 41), 5, "Design", None), "the same version is not written again");
        k.wait();
        assert_eq!(shade(&l[0].file), 40);
        k.keep(&doc(8, 60), 6, "Design", Some(&origin));
        k.wait();
        assert_eq!((list(&d).len(), shade(&l[0].file)), (1, 60));
        // the project was saved elsewhere since: the copy no longer goes over it
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
        std::fs::File::options().write(true).open(&origin).unwrap().set_modified(later).unwrap();
        assert_eq!(list(&d)[0].home(), None);
        // left while a copy is being written: nothing stays
        k.keep(&doc(1500, 70), 7, "Design", None);
        let job = k.job.take();
        k.forget();
        let _ = job.map(|j| j.join());
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0, "{:?}", list(&d));
        // the window never waits for the disk: nothing is written while the lock is held
        let src = include_str!("recovery.rs");
        let body = &src[src.find("\nfn write(").unwrap()..];
        let body = &body[..body.find("\n}").unwrap()];
        assert!(body.rfind("write_through(").unwrap() < body.find(".lock()").unwrap());
        // what a stop in the middle leaves is cleaned; a copy without its note is still offered
        std::fs::write(d.join("2-2.plume-tmp"), "half").unwrap();
        std::fs::write(d.join("3-3.json"), "{}").unwrap();
        project::save(&doc(8, 9), &d.join("4-4.plumecreate")).unwrap();
        let l = list(&d);
        assert_eq!((l.len(), l[0].note.clone()), (1, Note::default()));
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
        l[0].delete();
        assert!(list(&d).is_empty());
        let _ = std::fs::remove_dir_all(&data);
    }
}
