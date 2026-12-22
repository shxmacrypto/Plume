//! Dragging a file out of Plume Snap, into any app: Windows' own data object and drag, a copy only.

use std::path::Path;
use windows::Win32::Foundation::HWND;

// The file of the last drag asked for by a test: there it does not take place (without a pressed button, Windows would
// drop the file at once on whatever is under the person's real pointer).
#[cfg(feature = "test-hook")]
thread_local! { pub static LAST: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) }; }

/// Starts the drag; returns when it ends. True: it was dropped somewhere. Only from `Cx::after`.
#[cfg(feature = "test-hook")]
pub fn out(_hwnd: HWND, file: &Path) -> bool {
    LAST.with(|l| *l.borrow_mut() = Some(file.into()));
    true
}

#[cfg(not(feature = "test-hook"))]
pub fn out(hwnd: HWND, file: &Path) -> bool {
    use windows::{
        Win32::{
            System::{
                Com::{IBindCtx, IDataObject},
                Ole::{DROPEFFECT_COPY, IDropSource},
            },
            UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName, SHDoDragDrop},
        },
        core::HSTRING,
    };
    unsafe {
        let data = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(file), None)
            .and_then(|i| i.BindToHandler::<_, IDataObject>(None::<&IBindCtx>, &BHID_DataObject));
        data.is_ok_and(|d| SHDoDragDrop(Some(hwnd), &d, None::<&IDropSource>, DROPEFFECT_COPY).is_ok_and(|e| e == DROPEFFECT_COPY))
    }
}
