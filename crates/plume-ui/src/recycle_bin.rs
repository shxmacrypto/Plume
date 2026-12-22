//! The Recycle Bin, or nothing: what an app gives Windows with a file to delete, so that a file the bin cannot take (a
//! USB stick, a network folder, a file too big for it) is refused instead of deleted for good without a word.
//!
//! Windows gives up the bin for *all* the files of an operation as soon as one of them cannot go there: after a refusal
//! nothing has left, and the files are to be moved again one operation each.

use std::{cell::Cell, rc::Rc};
use windows::{
    Win32::{
        Foundation::E_ABORT,
        UI::Shell::{IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem, TSF_DELETE_RECYCLE_IF_POSSIBLE},
    },
    core::{HRESULT, PCWSTR, Ref, Result, implement},
};

/// To give to `IFileOperation::DeleteItem` (with `FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE`), and whether Windows was about
/// to delete for good, which was then refused.
pub fn only() -> (IFileOperationProgressSink, Rc<Cell<bool>>) {
    let refused = Rc::new(Cell::new(false));
    (OnlyToTheBin { refused: refused.clone() }.into(), refused)
}

/// Told by Windows before each file goes: one that would not land in the Recycle Bin is refused.
#[implement(IFileOperationProgressSink)]
struct OnlyToTheBin {
    refused: Rc<Cell<bool>>,
}

impl IFileOperationProgressSink_Impl for OnlyToTheBin_Impl {
    fn PreDeleteItem(&self, flags: u32, _: Ref<'_, IShellItem>) -> Result<()> {
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 != 0 {
            return Ok(());
        }
        self.refused.set(true);
        Err(E_ABORT.into())
    }
    fn StartOperations(&self) -> Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<'_, IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostRenameItem(&self, _: u32, _: Ref<'_, IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<'_, IShellItem>) -> Result<()> {
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Ref<'_, IShellItem>, _: Ref<'_, IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostMoveItem(&self, _: u32, _: Ref<'_, IShellItem>, _: Ref<'_, IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<'_, IShellItem>) -> Result<()> {
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Ref<'_, IShellItem>, _: Ref<'_, IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostCopyItem(&self, _: u32, _: Ref<'_, IShellItem>, _: Ref<'_, IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<'_, IShellItem>) -> Result<()> {
        Ok(())
    }
    fn PostDeleteItem(&self, _: u32, _: Ref<'_, IShellItem>, _: HRESULT, _: Ref<'_, IShellItem>) -> Result<()> {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<'_, IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostNewItem(&self, _: u32, _: Ref<'_, IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, _: HRESULT, _: Ref<'_, IShellItem>) -> Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> Result<()> {
        Ok(())
    }
}
