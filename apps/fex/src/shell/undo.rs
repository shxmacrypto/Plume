//! Ce qu'il faut pour annuler (Ctrl+Z) : envoyer à la Corbeille, déplacer, et sortir un élément de la Corbeille.
//! Envoyer et déplacer passent par le shell (mêmes boîtes de dialogue que l'Explorateur). Pour la Corbeille, Windows
//! garde pour chaque élément supprimé un fichier « $I… » qui dit d'où il vient, à côté de l'élément lui-même « $R… » :
//! le remettre en place, c'est renommer « $R… » vers son ancien chemin et effacer « $I… », ce que fait « Restaurer ».

use super::wide;
use std::{
    collections::HashSet,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        Foundation::HWND,
        System::Com::{CLSCTX_ALL, CoCreateInstance, IBindCtx},
        UI::Shell::{
            FILEOPERATION_FLAGS, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOFX_SHOWELEVATIONPROMPT, FileOperation, IFileOperation, IFileOperationProgressSink,
            IShellItem, SHCreateItemFromParsingName,
        },
    },
    core::PCWSTR,
};

fn item(p: &Path) -> windows::core::Result<IShellItem> {
    let w = wide(p);
    unsafe { SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None::<&IBindCtx>) }
}

/// Une opération du shell : `fill` y ajoute ses éléments. Faux si elle a échoué ou a été abandonnée.
fn run(owner: HWND, fill: impl FnOnce(&IFileOperation) -> windows::core::Result<()>) -> bool {
    run_with(owner, FOF_ALLOWUNDO | FOFX_SHOWELEVATIONPROMPT, fill)
}

fn run_with(owner: HWND, flags: FILEOPERATION_FLAGS, fill: impl FnOnce(&IFileOperation) -> windows::core::Result<()>) -> bool {
    unsafe {
        let go = || -> windows::core::Result<bool> {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            op.SetOperationFlags(flags)?;
            op.SetOwnerWindow(owner)?;
            fill(&op)?;
            op.PerformOperations()?;
            Ok(!op.GetAnyOperationsAborted()?.as_bool())
        };
        go().unwrap_or(false)
    }
}

/// Envoie des éléments à la Corbeille.
pub fn recycle(owner: HWND, paths: &[PathBuf]) -> bool {
    run(owner, |op| unsafe {
        for p in paths {
            op.DeleteItem(&item(p)?, None::<&IFileOperationProgressSink>)?;
        }
        Ok(())
    })
}

/// Envoie des fichiers à la Corbeille sans rien demander ni montrer, depuis un fil de travail. Ceux qu'elle ne peut pas
/// prendre (clé USB, réseau) restent où ils sont.
pub fn quietly_to_bin(paths: &[PathBuf]) {
    use windows::Win32::{
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
        UI::Shell::{FOF_NOERRORUI, FOF_SILENT, FOFX_RECYCLEONDELETE},
    };
    // (unit tests never touch the real Recycle Bin)
    if cfg!(test) || paths.is_empty() {
        return;
    }
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    let flags = FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT;
    let send = |paths: &[PathBuf]| {
        run_with(HWND::default(), flags, |op| unsafe {
            for p in paths {
                op.DeleteItem(&item(p)?, &plume_ui::recycle_bin::only().0)?;
            }
            Ok(())
        })
    };
    // un seul refus arrête toute l'opération : ceux qui restent partent alors un par un
    if !send(paths) {
        for p in paths.iter().filter(|p| p.exists()) {
            send(std::slice::from_ref(p));
        }
    }
    if com {
        unsafe { CoUninitialize() };
    }
}

/// Supprime des éléments de plusieurs dossiers (ce que le menu du shell ne sait pas faire en une fois) : vers la
/// Corbeille, ou pour de bon (`permanent`, Maj+Suppr), avec les questions de Windows.
pub fn delete(owner: HWND, paths: &[PathBuf], permanent: bool) -> bool {
    if !permanent {
        return recycle(owner, paths);
    }
    // (unit tests: no question, they run without anyone to answer)
    let ask = if cfg!(test) { FOF_NOCONFIRMATION } else { FILEOPERATION_FLAGS(0) };
    run_with(owner, FOFX_SHOWELEVATIONPROMPT | ask, |op| unsafe {
        for p in paths {
            op.DeleteItem(&item(p)?, None::<&IFileOperationProgressSink>)?;
        }
        Ok(())
    })
}

/// Déplace des éléments : (élément, dossier d'arrivée, nom à l'arrivée).
pub fn move_items(owner: HWND, moves: &[(PathBuf, PathBuf, String)]) -> bool {
    run(owner, |op| unsafe {
        for (from, dir, name) in moves {
            let to: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
            op.MoveItem(&item(from)?, &item(dir)?, PCWSTR(to.as_ptr()), None::<&IFileOperationProgressSink>)?;
        }
        Ok(())
    })
}

/// Le chemin d'origine noté dans un fichier « $I… » de la Corbeille, et l'heure de la suppression.
pub fn read_info(bytes: &[u8]) -> Option<(PathBuf, u64)> {
    let num = |at: usize| bytes.get(at..at + 8).map(|b| u64::from_le_bytes(b.try_into().unwrap()));
    let (version, when) = (num(0)?, num(16)?);
    let units: Vec<u16> = match version {
        // Windows 10 et 11 : longueur (en caractères, zéro final compris), puis le chemin
        2 => {
            let n = u32::from_le_bytes(bytes.get(24..28)?.try_into().ok()?) as usize;
            bytes.get(28..28 + n * 2)?.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect()
        }
        // Vista à 8.1 : 260 caractères
        1 => bytes.get(24..24 + 520)?.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect(),
        _ => return None,
    };
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    Some((PathBuf::from(String::from_utf16_lossy(&units[..end])), when))
}

/// Les dossiers de Corbeille lisibles d'un disque : celui de l'utilisateur (« X:\$Recycle.Bin\<SID> »).
fn bins(drive: &Path) -> Vec<PathBuf> {
    // PLUME_FEX_RECYCLE_ROOT (essais) : une Corbeille factice
    let root = std::env::var_os("PLUME_FEX_RECYCLE_ROOT").map(PathBuf::from).unwrap_or_else(|| drive.join("$Recycle.Bin"));
    std::fs::read_dir(&root).map(|r| r.flatten().map(|e| e.path()).filter(|p| std::fs::read_dir(p).is_ok()).collect()).unwrap_or_default()
}

/// Those of `originals` that arrived in the Recycle Bin at `since` (FILETIME) or after. Each bin is gone through once,
/// and only its newest records are read: it may hold thousands, and the window waits.
pub fn binned(originals: &[PathBuf], since: u64) -> Vec<PathBuf> {
    let key = |p: &Path| p.to_string_lossy().to_ascii_lowercase();
    let drives: HashSet<&Path> = originals.iter().filter_map(|p| p.ancestors().last()).collect();
    // (a record is written as the item goes; ten seconds more for file systems with coarse dates)
    let recent = since.saturating_sub(10 * 10_000_000);
    let mut arrived = HashSet::new();
    for bin in drives.into_iter().flat_map(bins) {
        let Ok(list) = std::fs::read_dir(&bin) else { continue };
        for e in list.flatten() {
            if !e.file_name().to_string_lossy().starts_with("$I") || !e.metadata().is_ok_and(|m| m.last_write_time() >= recent) {
                continue;
            }
            if let Some((from, when)) = std::fs::read(e.path()).ok().and_then(|b| read_info(&b))
                && when >= since
            {
                arrived.insert(key(&from));
            }
        }
    }
    originals.iter().filter(|p| arrived.contains(&key(p))).cloned().collect()
}

/// Remet en place des éléments envoyés à la Corbeille (le plus récent, pour chaque chemin), seulement s'ils y sont
/// arrivés à `since` (FILETIME) ou après : une copie plus ancienne du même chemin (supprimée hier) ne revient jamais
/// à la place de celle d'aujourd'hui, partie pour de bon. Rend ceux remis en place.
pub fn restore(originals: &[PathBuf], since: u64) -> Vec<PathBuf> {
    let same = |a: &Path, b: &Path| a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy());
    let mut done = vec![];
    for original in originals {
        if original.exists() {
            continue;
        }
        let Some(drive) = original.ancestors().last().map(Path::to_path_buf) else { continue };
        // la suppression la plus récente de ce chemin
        let mut best: Option<(u64, PathBuf, PathBuf)> = None;
        for bin in bins(&drive) {
            let Ok(list) = std::fs::read_dir(&bin) else { continue };
            for e in list.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                let Some(rest) = name.strip_prefix("$I") else { continue };
                let Some((from, when)) = std::fs::read(e.path()).ok().and_then(|b| read_info(&b)) else { continue };
                if same(&from, original) && when >= since && best.as_ref().is_none_or(|b| when > b.0) {
                    best = Some((when, e.path(), bin.join(format!("$R{rest}"))));
                }
            }
        }
        if let Some((_, info, data)) = best
            && data.exists()
            && original.parent().is_some_and(Path::is_dir)
            && std::fs::rename(&data, original).is_ok()
        {
            let _ = std::fs::remove_file(info);
            done.push(original.clone());
        }
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info_v2(path: &str, when: u64) -> Vec<u8> {
        let units: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
        let mut b = vec![];
        b.extend(2u64.to_le_bytes());
        b.extend(123u64.to_le_bytes());
        b.extend(when.to_le_bytes());
        b.extend((units.len() as u32).to_le_bytes());
        units.iter().for_each(|u| b.extend(u.to_le_bytes()));
        b
    }

    #[test]
    fn reads_recycle_bin_records() {
        let (p, w) = read_info(&info_v2(r"C:\Users\Sam\Été\notes.txt", 77)).unwrap();
        assert_eq!((p, w), (PathBuf::from(r"C:\Users\Sam\Été\notes.txt"), 77));
        let mut v1 = vec![];
        v1.extend(1u64.to_le_bytes());
        v1.extend(5u64.to_le_bytes());
        v1.extend(9u64.to_le_bytes());
        let units: Vec<u16> = r"D:\old.txt".encode_utf16().collect();
        units.iter().for_each(|u| v1.extend(u.to_le_bytes()));
        v1.resize(24 + 520, 0);
        assert_eq!(read_info(&v1).unwrap().0, PathBuf::from(r"D:\old.txt"));
        assert!(read_info(&[1, 2, 3]).is_none());
        assert!(read_info(&info_v2("x", 1)[..20]).is_none());
    }

    #[test]
    fn restores_the_latest_copy_from_a_bin() {
        let root = std::env::temp_dir().join(format!("fex-undo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (bin, home) = (root.join("bin").join("S-1-5-21-test"), root.join("home"));
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        let original = home.join("notes.txt");
        // deux suppressions du même fichier : la plus récente revient
        std::fs::write(bin.join("$IAAA.txt"), info_v2(&original.to_string_lossy(), 10)).unwrap();
        std::fs::write(bin.join("$RAAA.txt"), b"old").unwrap();
        std::fs::write(bin.join("$IBBB.txt"), info_v2(&original.to_string_lossy(), 20)).unwrap();
        std::fs::write(bin.join("$RBBB.txt"), b"new").unwrap();
        unsafe { std::env::set_var("PLUME_FEX_RECYCLE_ROOT", root.join("bin")) };
        assert_eq!(restore(std::slice::from_ref(&original), 0), std::slice::from_ref(&original));
        assert_eq!(std::fs::read(&original).unwrap(), b"new");
        assert!(!bin.join("$IBBB.txt").exists() && bin.join("$IAAA.txt").exists());
        // déjà là : rien n'est touché
        assert!(restore(std::slice::from_ref(&original), 0).is_empty());
        // F6 : supprimé pour de bon tout à l'heure (Maj+Suppr, trop gros pour la Corbeille) ; la Corbeille n'a qu'une
        // copie d'hier (when = 10) : Ctrl+Z ne doit pas la ramener comme si c'était celle d'aujourd'hui
        std::fs::remove_file(&original).unwrap();
        assert!(restore(std::slice::from_ref(&original), 15).is_empty(), "an older copy is not brought back");
        assert!(!original.exists() && bin.join("$RAAA.txt").exists());
        // the same delete, to know what to announce: only what has just arrived in the bin counts, not what went for good
        // (`notes.txt` has no more than its old record), nor what is not there at all
        let kept = home.join("Été.txt");
        std::fs::write(bin.join("$ICCC.txt"), info_v2(&kept.to_string_lossy().replace("home", "HOME"), 30)).unwrap();
        assert_eq!(binned(&[original.clone(), kept.clone(), home.join("other.txt")], 15), std::slice::from_ref(&kept));
        assert!(binned(std::slice::from_ref(&original), 15).is_empty());
        unsafe { std::env::remove_var("PLUME_FEX_RECYCLE_ROOT") };
        let _ = std::fs::remove_dir_all(&root);
    }
}
