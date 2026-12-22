//! Annuler (Ctrl+Z) : ce que Plume FEx a fait, le plus récent d'abord. Renommer, créer un dossier, coller (copier ou
//! déplacer), supprimer vers la Corbeille. Une suppression définitive (Maj+Suppr) ne s'annule pas.

use super::App;
use crate::shell::{ops, undo};
use std::path::PathBuf;
use windows::Win32::Foundation::HWND;

/// Ce qu'il faut pour défaire une opération.
pub enum Undo {
    /// L'élément s'appelle maintenant `now` ; il s'appelait `old_name`.
    Rename {
        now: PathBuf,
        old_name: String,
    },
    NewFolder(PathBuf),
    /// Plusieurs éléments renommés d'un coup : où ils sont, leur ancien nom.
    Names(Vec<(PathBuf, String)>),
    /// Un collage : (d'où venait l'élément, où il a été collé). `moved` : couper-coller (il a quitté sa place).
    Pasted {
        moved: bool,
        items: Vec<(PathBuf, PathBuf)>,
    },
    /// Les chemins d'origine d'éléments envoyés à la Corbeille, et l'heure (FILETIME) juste avant l'envoi.
    Recycled {
        paths: Vec<PathBuf>,
        since: u64,
    },
}

/// Pas plus de cinquante opérations en mémoire.
const KEEP: usize = 50;

impl App {
    pub(super) fn remember(&mut self, u: Undo) {
        // ce qui part à la Corbeille se dit, avec de quoi revenir en arrière
        let binned = match &u {
            Undo::Recycled { paths, .. } => Some(self.s.count(paths.len() as u64, self.s.item)),
            _ => None,
        };
        self.undo.push(u);
        if self.undo.len() > KEEP {
            self.undo.remove(0);
        }
        if let Some(n) = binned {
            self.toast_undo(self.s.fill(self.s.binned, &[&n]));
        }
    }

    /// Un message sur la dernière opération, avec « Annuler ».
    pub(super) fn toast_undo(&mut self, text: String) {
        self.toast(text);
        self.toast_undo = true;
    }

    /// Défait la dernière opération.
    pub(super) fn undo_last(&mut self) {
        let Some(u) = self.undo.pop() else {
            self.toast(self.s.nothing_to_undo.to_string());
            return;
        };
        let hwnd = self.win.hwnd.0 as isize;
        self.later(move |win| {
            let owner = HWND(hwnd as _);
            let ok = match u {
                Undo::Rename { now, old_name } => now.exists() && ops::rename(owner, &now, &old_name),
                Undo::Names(items) => super::names::run(&items).is_ok(),
                // seulement s'il est encore vide : rien de ce qu'on y a mis depuis ne disparaît
                Undo::NewFolder(dir) => std::fs::remove_dir(&dir).is_ok(),
                Undo::Pasted { moved: false, items } => {
                    let made: Vec<PathBuf> = items.into_iter().map(|(_, to)| to).filter(|p| p.exists()).collect();
                    !made.is_empty() && undo::recycle(owner, &made)
                }
                Undo::Pasted { moved: true, items } => {
                    let back: Vec<(PathBuf, PathBuf, String)> = items
                        .into_iter()
                        .filter(|(from, to)| to.exists() && !from.exists())
                        .filter_map(|(from, to)| Some((to, from.parent()?.to_path_buf(), from.file_name()?.to_string_lossy().into_owned())))
                        .collect();
                    !back.is_empty() && undo::move_items(owner, &back)
                }
                Undo::Recycled { paths, since } => {
                    let n = paths.len();
                    undo::restore(&paths, since).len() == n
                }
            };
            super::actions::with_app(win, |app, _| {
                let s = app.s;
                app.toast(if ok { s.undone } else { s.undo_failed }.to_string());
                app.check_now();
            });
        });
    }
}

/// Maintenant, en FILETIME (centaines de nanosecondes depuis 1601, UTC), comme les fichiers « $I… » de la Corbeille.
pub fn filetime_now() -> u64 {
    let d = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    (d.as_secs() + 11_644_473_600) * 10_000_000 + d.subsec_nanos() as u64 / 100
}

/// What Ctrl+Z will undo after a paste of `planned` (from, to): called once the paste has run.
/// Only the targets that exist now (they did not before the paste) are kept.
pub fn paste_record(moved: bool, planned: Vec<(PathBuf, PathBuf)>) -> Option<Undo> {
    let items: Vec<(PathBuf, PathBuf)> = planned.into_iter().filter(|(_, to)| std::fs::symlink_metadata(to).is_ok()).collect();
    (!items.is_empty()).then_some(Undo::Pasted { moved, items })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// F5: a paste that did not happen (cancelled, failed) leaves nothing for Ctrl+Z, so a file made later under
    /// the same name is never sent to the Recycle Bin; a partial paste records only what it made.
    #[test]
    fn only_what_the_paste_made_is_undone() {
        let d = std::env::temp_dir().join(format!("fex-paste-undo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let planned = vec![(PathBuf::from(r"C:\src\a.txt"), d.join("a.txt")), (PathBuf::from(r"C:\src\b.txt"), d.join("b.txt"))];
        assert!(paste_record(false, planned.clone()).is_none(), "nothing was pasted");
        std::fs::write(d.join("b.txt"), b"pasted").unwrap();
        match paste_record(true, planned) {
            Some(Undo::Pasted { moved: true, items }) => assert_eq!(items, vec![(PathBuf::from(r"C:\src\b.txt"), d.join("b.txt"))]),
            _ => panic!("the pasted file is recorded"),
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
