//! Opérations sur les fichiers. Tout ce qui déplace, copie ou supprime passe par le shell de Windows
//! (mêmes boîtes de dialogue, même corbeille, même « Annuler » que l'Explorateur).

use super::wide;
use std::path::{Path, PathBuf};
use windows::{
    Win32::{
        Foundation::{HANDLE, HWND},
        System::{
            Com::{CLSCTX_ALL, CoCreateInstance, IBindCtx},
            DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
        },
        UI::Shell::{
            FOF_ALLOWUNDO, FOFX_SHOWELEVATIONPROMPT, FileOperation, IFileOperation, IFileOperationProgressSink, IShellItem, SHCreateItemFromParsingName,
        },
    },
    core::PCWSTR,
};

const CF_UNICODETEXT: u32 = 13;

/// Caractères interdits dans un nom de fichier sous Windows.
pub const FORBIDDEN: &str = "\\ / : * ? \" < > |";

/// Le nom est-il acceptable pour un fichier ou un dossier ?
pub fn valid_name(name: &str) -> bool {
    let n = name.trim();
    !n.is_empty()
        && n != "."
        && n != ".."
        && !n.chars().any(|c| matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || (c as u32) < 32)
        && !n.ends_with(['.', ' '])
}

/// Renomme un fichier ou un dossier par le shell : annulable, avec les questions de Windows (nom déjà pris,
/// droits d'administrateur). Faux si l'opération a échoué ou a été abandonnée. Peut ouvrir des boîtes de
/// dialogue : à appeler depuis `Cx::after`.
pub fn rename(owner: HWND, path: &Path, new_name: &str) -> bool {
    unsafe {
        let run = || -> windows::core::Result<bool> {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            op.SetOperationFlags(FOF_ALLOWUNDO | FOFX_SHOWELEVATIONPROMPT)?;
            op.SetOwnerWindow(owner)?;
            let from = wide(path);
            let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(from.as_ptr()), None::<&IBindCtx>)?;
            let to: Vec<u16> = new_name.encode_utf16().chain(Some(0)).collect();
            op.RenameItem(&item, PCWSTR(to.as_ptr()), None::<&IFileOperationProgressSink>)?;
            op.PerformOperations()?;
            Ok(!op.GetAnyOperationsAborted()?.as_bool())
        };
        run().unwrap_or(false)
    }
}

/// Premier nom libre dans `dir` : « Nouveau dossier », « Nouveau dossier (2) »…
pub fn free_name(dir: &Path, base: &str) -> String {
    let mut name = base.to_string();
    let mut n = 2;
    while dir.join(&name).exists() {
        name = format!("{base} ({n})");
        n += 1;
    }
    name
}

/// Le `n`-ième nom à essayer pour garder deux éléments : « notes.txt », « notes (2).txt », « photos (2) » (l'extension
/// reste à la fin d'un fichier ; « .bashrc » n'en a pas).
pub fn numbered(name: &str, n: u32, dir: bool) -> String {
    if n < 2 {
        return name.to_string();
    }
    match name.rfind('.') {
        Some(i) if !dir && i > 0 => format!("{} ({n}){}", &name[..i], &name[i..]),
        _ => format!("{name} ({n})"),
    }
}

/// Premier nom libre dans `folder` pour y garder un élément à côté de celui qui porte déjà ce nom.
pub fn free_beside(folder: &Path, name: &str, dir: bool) -> String {
    (1..).map(|n| numbered(name, n, dir)).find(|n| std::fs::symlink_metadata(folder.join(n)).is_err()).unwrap_or_else(|| name.to_string())
}

/// Le nom provisoire (libre) d'un fichier ou d'un dossier qui arrive : « rapport.pdf.part ».
pub fn part_name(to: &Path) -> PathBuf {
    let name = format!("{}.part", to.file_name().unwrap_or_default().to_string_lossy());
    let dir = to.parent().unwrap_or(to);
    dir.join(free_beside(dir, &name, false))
}

/// Un nom venu d'ailleurs (serveur, archive) devenu acceptable pour Windows.
pub fn windows_name(name: &str) -> String {
    let clean: String = name.chars().map(|c| if r#"<>:"/\|?*"#.contains(c) || c.is_control() { '_' } else { c }).collect();
    let clean = clean.trim_end_matches(['.', ' ']);
    // les noms de périphériques (« con.txt ») ne désignent pas un fichier
    let stem = clean.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.ends_with(|c: char| ('1'..='9').contains(&c)));
    if clean.is_empty() || device { format!("_{clean}") } else { clean.to_string() }
}

/// Donne son nom définitif à un élément du même disque, sans jamais écraser : une erreur si le nom est pris.
/// (Un antivirus tient parfois un fichier neuf quelques instants : on réessaie un peu.)
pub fn move_new(from: &Path, to: &Path) -> std::io::Result<()> {
    use windows::Win32::Storage::FileSystem::{MOVE_FILE_FLAGS, MoveFileExW};
    // (chemins longs compris : la forme que Windows ne limite pas)
    let long = |p: &Path| -> Vec<u16> {
        let text = p.as_os_str().to_string_lossy();
        if p.as_os_str().len() < 240 || text.starts_with(r"\\") { wide(p) } else { wide(Path::new(&format!(r"\\?\{text}"))) }
    };
    let (a, b) = (long(from), long(to));
    for k in 0.. {
        match unsafe { MoveFileExW(PCWSTR(a.as_ptr()), PCWSTR(b.as_ptr()), MOVE_FILE_FLAGS(0)) } {
            Ok(()) => return Ok(()),
            // 5 : accès refusé, 32 : ouvert ailleurs
            Err(e) if k < 15 && matches!(e.code().0 as u32 & 0xFFFF, 5 | 32) && std::fs::symlink_metadata(to).is_err() => {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            Err(e) => return Err(std::io::Error::from_raw_os_error((e.code().0 as u32 & 0xFFFF) as i32)),
        }
    }
    unreachable!()
}

/// Ce que devient un élément qui arrive dans un dossier où son nom est déjà pris.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clash {
    Replace,
    /// Il reçoit un nom libre (« notes (2).md »).
    KeepBoth,
    Skip,
}

/// Crée un dossier au premier nom libre et renvoie son nom.
pub fn new_folder(dir: &Path, base: &str) -> std::io::Result<String> {
    let name = free_name(dir, base);
    std::fs::create_dir(dir.join(&name))?;
    Ok(name)
}

/// Texte « Copier le chemin d'accès » : un chemin par ligne, entre guillemets comme dans l'Explorateur.
pub fn paths_text(paths: &[PathBuf]) -> String {
    paths.iter().map(|p| format!("\"{}\"", p.display())).collect::<Vec<_>>().join("\r\n")
}

/// Les chemins d'une liste de fichiers déposés ou copiés (le format CF_HDROP de Windows).
pub fn dropped_files(list: windows::Win32::UI::Shell::HDROP) -> Vec<PathBuf> {
    use windows::Win32::UI::Shell::DragQueryFileW;
    unsafe {
        (0..DragQueryFileW(list, u32::MAX, None))
            .map(|i| {
                let mut name = vec![0u16; DragQueryFileW(list, i, None) as usize + 1];
                DragQueryFileW(list, i, Some(&mut name));
                PathBuf::from(super::from_wide(&name))
            })
            .collect()
    }
}

/// Les fichiers copiés dans le presse-papiers (vide : il contient autre chose, ou rien).
pub fn clipboard_files(owner: HWND) -> Vec<PathBuf> {
    // (test builds: with a picture that stands for the clipboard, the files of the real one are never pasted)
    #[cfg(feature = "test-hook")]
    if std::env::var_os("PLUME_FEX_TEST_CLIP").is_some() {
        return vec![];
    }
    use windows::Win32::{
        System::{DataExchange::GetClipboardData, Ole::CF_HDROP},
        UI::Shell::HDROP,
    };
    unsafe {
        if OpenClipboard(Some(owner)).is_err() {
            return vec![];
        }
        let files = GetClipboardData(CF_HDROP.0 as u32).map(|h| dropped_files(HDROP(h.0))).unwrap_or_default();
        let _ = CloseClipboard();
        files
    }
}

/// Les fichiers du presse-papiers ont-ils été coupés (et non copiés) ? Le format « Preferred DropEffect » le dit.
pub fn clipboard_cut(owner: HWND) -> bool {
    use windows::Win32::System::DataExchange::{GetClipboardData, RegisterClipboardFormatW};
    unsafe {
        let format = RegisterClipboardFormatW(windows::core::w!("Preferred DropEffect"));
        if format == 0 || OpenClipboard(Some(owner)).is_err() {
            return false;
        }
        let mut cut = false;
        if let Ok(h) = GetClipboardData(format) {
            let mem = windows::Win32::Foundation::HGLOBAL(h.0);
            let p = GlobalLock(mem) as *const u32;
            if !p.is_null() {
                cut = *p & 2 != 0; // DROPEFFECT_MOVE
                let _ = GlobalUnlock(mem);
            }
        }
        let _ = CloseClipboard();
        cut
    }
}

/// Place un texte dans le presse-papiers.
pub fn copy_text(owner: HWND, text: &str) -> bool {
    let data: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    unsafe {
        if OpenClipboard(Some(owner)).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let mut ok = false;
        if let Ok(mem) = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2) {
            let p = GlobalLock(mem) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
                let _ = GlobalUnlock(mem);
                // le presse-papiers devient propriétaire de la mémoire
                ok = SetClipboardData(CF_UNICODETEXT, Some(HANDLE(mem.0))).is_ok();
            }
        }
        let _ = CloseClipboard();
        ok
    }
}

/// Marque ce qui vient d'un serveur comme venu d'Internet (« Mark of the Web », zone 3), comme le fait un navigateur :
/// SmartScreen, le mode protégé d'Office et le blocage des macros s'appliquent alors aux fichiers téléchargés. Un
/// dossier : chaque fichier dedans (les liens ne sont pas suivis). Sans effet sur un disque qui ne le permet pas (FAT).
pub fn mark_from_internet(path: &Path) {
    mark_with(path, b"[ZoneTransfer]\r\nZoneId=3\r\n");
}

/// La marque d'un fichier venu d'Internet, telle qu'elle est écrite ; `None` s'il n'en porte pas.
pub fn internet_mark(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut mark = vec![];
    std::fs::File::open(stream(path)).ok()?.take(64 << 10).read_to_end(&mut mark).ok()?;
    (!mark.is_empty()).then_some(mark)
}

fn stream(path: &Path) -> PathBuf {
    let mut ads = path.as_os_str().to_owned();
    ads.push(":Zone.Identifier");
    PathBuf::from(ads)
}

/// Écrit cette marque sur un fichier, ou sur chaque fichier d'un dossier. Leurs dates et leur lecture seule restent.
pub fn mark_with(path: &Path, mark: &[u8]) {
    use std::os::windows::fs::OpenOptionsExt;
    let mut left = vec![path.to_path_buf()];
    while let Some(p) = left.pop() {
        let Ok(m) = std::fs::symlink_metadata(&p) else { continue };
        if m.file_type().is_symlink() {
            continue;
        }
        if m.is_dir() {
            left.extend(std::fs::read_dir(&p).into_iter().flatten().flatten().map(|e| e.path()));
            continue;
        }
        let locked = m.permissions().readonly();
        let lock = |on: bool| {
            let mut rights = m.permissions();
            rights.set_readonly(on);
            let _ = std::fs::set_permissions(&p, rights);
        };
        if locked {
            lock(false);
        }
        let _ = std::fs::write(stream(&p), mark);
        // (écrire la marque change la date du fichier)
        if let (Ok(t), Ok(f)) = (m.modified(), std::fs::File::options().access_mode(0x100).open(&p)) {
            let _ = f.set_modified(t);
        }
        if locked {
            lock(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert!(valid_name("notes.txt"));
        assert!(valid_name("  Nouveau dossier "));
        assert!(valid_name(".gitignore"));
        // les espaces autour du nom sont retirés avant le test, comme le fait Windows
        assert!(valid_name("space "));
        for bad in ["", "  ", ".", "..", "a/b", "a\\b", "c:d", "what?", "x*", "\"q\"", "a<b", "a|b", "tab\there", "dot."] {
            assert!(!valid_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn free_names_and_new_folder() {
        let dir = std::env::temp_dir().join(format!("fex-ops-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(free_name(&dir, "New folder"), "New folder");
        assert_eq!(new_folder(&dir, "New folder").unwrap(), "New folder");
        assert_eq!(new_folder(&dir, "New folder").unwrap(), "New folder (2)");
        assert_eq!(new_folder(&dir, "New folder").unwrap(), "New folder (3)");
        assert!(dir.join("New folder (3)").is_dir());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn names_from_elsewhere_and_names_already_taken() {
        for (from, to) in
            [("a:b?.txt", "a_b_.txt"), ("end. ", "end"), ("con.txt", "_con.txt"), ("COM1", "_COM1"), ("COM10", "COM10"), ("..", "_"), ("日本", "日本")]
        {
            assert_eq!(windows_name(from), to);
        }
        let dir = std::env::temp_dir().join(format!("fex-taken-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("v1.2")).unwrap();
        for f in ["a.txt", "a (2).txt", ".bashrc"] {
            std::fs::write(dir.join(f), b"mine").unwrap();
        }
        assert_eq!(free_beside(&dir, "a.txt", false), "a (3).txt");
        assert_eq!(free_beside(&dir, "v1.2", true), "v1.2 (2)");
        assert_eq!(free_beside(&dir, ".bashrc", false), ".bashrc (2)");
        // a name taken is never written over
        assert!(move_new(&dir.join("a.txt"), &dir.join("A (2).TXT")).is_err());
        assert_eq!(std::fs::read(dir.join("a (2).txt")).unwrap(), b"mine");
        move_new(&dir.join("a.txt"), &dir.join("b.txt")).unwrap();
        assert!(!dir.join("a.txt").exists() && dir.join("b.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn copy_as_path_text() {
        let t = paths_text(&[PathBuf::from(r"C:\a b\c.txt"), PathBuf::from(r"D:\x")]);
        assert_eq!(t, "\"C:\\a b\\c.txt\"\r\n\"D:\\x\"");
    }
    /// F4 : un fichier téléchargé d'un serveur porte la marque d'Internet, ceux d'un dossier téléchargé aussi.
    #[test]
    fn downloads_are_marked_from_the_internet() {
        let dir = std::env::temp_dir().join(format!("fex-motw-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("folder").join("inner")).unwrap();
        for f in ["macro.docm", "folder/run.js", "folder/inner/tool.exe"] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        mark_from_internet(&dir.join("macro.docm"));
        mark_from_internet(&dir.join("folder"));
        for f in ["macro.docm", "folder/run.js", "folder/inner/tool.exe"] {
            let ads = format!("{}:Zone.Identifier", dir.join(f).display());
            let zone = std::fs::read_to_string(&ads).unwrap_or_default();
            assert!(zone.contains("ZoneId=3"), "{f}: {zone:?}");
            assert_eq!(std::fs::read(dir.join(f)).unwrap(), b"x", "the content stays");
        }
        // a read-only file gets it too, and keeps its date
        let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_500_000_000);
        let locked = dir.join("locked.js");
        std::fs::write(&locked, b"x").unwrap();
        std::fs::File::options().write(true).open(&locked).unwrap().set_modified(old).unwrap();
        let mut rights = std::fs::metadata(&locked).unwrap().permissions();
        rights.set_readonly(true);
        std::fs::set_permissions(&locked, rights.clone()).unwrap();
        assert_eq!(internet_mark(&locked), None);
        mark_from_internet(&locked);
        assert!(internet_mark(&locked).is_some());
        let m = std::fs::metadata(&locked).unwrap();
        assert_eq!((m.modified().unwrap(), m.permissions().readonly()), (old, true));
        #[allow(clippy::permissions_set_readonly_false)]
        rights.set_readonly(false);
        std::fs::set_permissions(&locked, rights).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
