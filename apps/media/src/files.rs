//! What Plume Media does to files besides opening and turning them: to the Recycle Bin, and to the clipboard (to paste
//! them in a folder or a message). A test build touches neither: files "deleted" go to a folder, the list "copied" to
//! a text file, both in the data folder.

use plume_ui::recycle_bin;
use std::{
    borrow::Cow,
    os::windows::ffi::OsStringExt,
    path::{Component, Path, PathBuf, Prefix},
};
use windows::{
    Win32::{
        System::Com::{CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx},
        UI::Shell::{
            FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOFX_RECYCLEONDELETE, FileOperation, IFileOperation, IFileOperationProgressSink,
            IShellItem, SHCreateItemFromParsingName,
        },
    },
    core::{HSTRING, Result},
};

/// Moves files to the Recycle Bin and gives back those that left. A file the Recycle Bin cannot take (a USB stick, a
/// camera's card, a network folder, a file too big for it) stays where it is: Windows would delete it for good, and the
/// question asked says it can come back. To be called away from the window's thread.
pub fn recycle(paths: &[PathBuf]) -> Vec<PathBuf> {
    if cfg!(any(test, feature = "test-hook")) {
        return fake_recycle(paths);
    }
    recycle_real(paths)
}

/// One move per file: Windows gives up the Recycle Bin for all the files of a move as soon as one of them cannot go
/// there.
fn recycle_real(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut left: Vec<&PathBuf> = paths.iter().filter(|p| p.is_file()).collect();
    for wait in 0..5 {
        if wait > 0 {
            // (a video just closed is let go by Windows a moment later)
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        left.retain(|p| {
            let (sink, refused) = recycle_bin::only();
            let _ = recycle_one(p, &sink);
            p.exists() && !refused.get()
        });
        if left.is_empty() {
            break;
        }
    }
    paths.iter().filter(|p| !p.exists()).cloned().collect()
}

fn recycle_one(path: &Path, sink: &IFileOperationProgressSink) -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        op.SetOperationFlags(FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI)?;
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None)?;
        op.DeleteItem(&item, sink)?;
        op.PerformOperations()
    }
}

fn fake_recycle(paths: &[PathBuf]) -> Vec<PathBuf> {
    let bin = crate::settings::data_dir().join("test-bin");
    let _ = std::fs::create_dir_all(&bin);
    let gone = |p: &&PathBuf| p.file_name().is_some_and(|n| std::fs::rename(p, bin.join(n)).is_ok());
    paths.iter().filter(gone).cloned().collect()
}

/// The list of a CF_HDROP: a DROPFILES header, then the paths, each ended by a zero, and one more zero.
pub fn drop_list(paths: &[PathBuf]) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt;
    let mut b = Vec::new();
    b.extend_from_slice(&20u32.to_le_bytes());
    b.extend_from_slice(&[0u8; 12]);
    b.extend_from_slice(&1u32.to_le_bytes());
    for u in paths.iter().flat_map(|p| p.as_os_str().encode_wide().chain(Some(0))).chain(Some(0)) {
        b.extend_from_slice(&u.to_le_bytes());
    }
    b
}

/// Puts files on the clipboard, as File Explorer's Copy does.
pub fn copy(hwnd: windows::Win32::Foundation::HWND, paths: &[PathBuf]) -> bool {
    use windows::Win32::{
        Foundation::HANDLE,
        System::{
            DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
        },
    };
    const CF_HDROP: u32 = 15;
    if paths.is_empty() {
        return false;
    }
    if cfg!(any(test, feature = "test-hook")) {
        let list: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
        return std::fs::write(crate::settings::data_dir().join("test-clipboard.txt"), list.join("\n")).is_ok();
    }
    let data = drop_list(paths);
    unsafe {
        let Ok(mem) = GlobalAlloc(GMEM_MOVEABLE, data.len()) else { return false };
        let to = GlobalLock(mem) as *mut u8;
        if to.is_null() {
            return false;
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), to, data.len());
        let _ = GlobalUnlock(mem);
        if OpenClipboard(Some(hwnd)).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        // (from here the memory is Windows')
        let ok = SetClipboardData(CF_HDROP, Some(HANDLE(mem.0))).is_ok();
        let _ = CloseClipboard();
        ok
    }
}

/// A path as Windows' older interfaces take it when it is long (a folder of more than 260 characters): in its raw form.
/// Only to open a file: what is kept, shown or compared is the plain path.
pub fn long(p: &Path) -> Cow<'_, Path> {
    use std::os::windows::ffi::OsStrExt;
    if p.as_os_str().encode_wide().count() < LONG {
        return Cow::Borrowed(p);
    }
    // (the raw form knows neither "/" nor "..")
    let Ok(whole) = std::path::absolute(p) else { return Cow::Borrowed(p) };
    let mut raw = std::ffi::OsString::from(match whole.components().next() {
        Some(Component::Prefix(d)) if matches!(d.kind(), Prefix::Disk(_)) => r"\\?\",
        Some(Component::Prefix(d)) if matches!(d.kind(), Prefix::UNC(..)) => r"\\?\UNC",
        _ => return Cow::Owned(whole),
    });
    let text: Vec<u16> = whole.as_os_str().encode_wide().collect();
    // (`\\server\share` becomes `\\?\UNC\server\share`)
    raw.push(std::ffi::OsString::from_wide(if text.starts_with(&[92, 92]) { &text[1..] } else { &text }));
    Cow::Owned(raw.into())
}

/// From this length on, a path is given in its raw form (a folder may not be longer than 248 characters without it).
const LONG: usize = 248;

/// The name of a file, for the interface.
pub fn name(p: &Path) -> String {
    p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_of_files_for_the_clipboard() {
        let b = drop_list(&[PathBuf::from("C:\\é.jpg"), PathBuf::from("D:\\b.png")]);
        assert_eq!((b[0], b[16]), (20, 1));
        let u: Vec<u16> = b[20..].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        assert_eq!(String::from_utf16(&u).unwrap(), "C:\\é.jpg\0D:\\b.png\0\0");
    }

    #[test]
    fn long_paths_in_their_raw_form() {
        let short = Path::new(r"C:\Photos\a.jpg");
        assert_eq!(long(short), short);
        let deep = "x".repeat(250);
        assert_eq!(long(Path::new(&format!(r"C:\{deep}\a.jpg"))), PathBuf::from(format!(r"\\?\C:\{deep}\a.jpg")));
        assert_eq!(long(Path::new(&format!(r"C:/p/../{deep}/a.jpg"))), PathBuf::from(format!(r"\\?\C:\{deep}\a.jpg")));
        assert_eq!(long(Path::new(&format!(r"\\nas\share\{deep}\a.jpg"))), PathBuf::from(format!(r"\\?\UNC\nas\share\{deep}\a.jpg")));
        let raw = format!(r"\\?\C:\{deep}\a.jpg");
        assert_eq!(long(Path::new(&raw)), Path::new(&raw));
    }

    /// By hand only (it uses the real Recycle Bin): PLUME_MEDIA_BIN_TEST holds two folders of a test, "with a bin;without".
    #[test]
    #[ignore]
    fn only_what_the_bin_takes_leaves() {
        let v = std::env::var("PLUME_MEDIA_BIN_TEST").unwrap();
        let (with, without) = v.split_once(';').unwrap();
        let make = |d: &str, n: &str| {
            let p = Path::new(d).join(n);
            std::fs::write(&p, b"plume test").unwrap();
            p
        };
        let (a, b, c) = (make(with, "plume-bin-a.txt"), make(without, "plume-bin-b.txt"), make(with, "plume-bin-c.txt"));
        assert_eq!(recycle_real(&[a.clone(), b.clone(), c.clone()]), [a, c]);
        assert!(b.exists());
        std::fs::remove_file(b).unwrap();
    }
}
