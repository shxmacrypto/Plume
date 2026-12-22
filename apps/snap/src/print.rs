//! Printing one picture: Windows' print dialog, then the picture centred in the printable area, never made larger than
//! its size on a screen, turned when it lies the other way than the paper. A test build opens no dialog.

use crate::pic::Bgra;
use std::sync::Arc;
use windows::Win32::Foundation::HWND;

/// Where a picture of `w` × `h` goes on `aw` × `ah` dots at `dpi`: (x, y, w, h). A small one keeps its natural size
/// (96 pixels an inch) instead of filling the sheet.
#[cfg(any(test, not(feature = "test-hook")))]
fn place(w: f32, h: f32, aw: f32, ah: f32, dpi: f32) -> (i32, i32, i32, i32) {
    let k = (aw / w.max(1.0)).min(ah / h.max(1.0)).min(dpi / 96.0);
    let (w, h) = (w * k, h * k);
    (((aw - w) / 2.0) as i32, ((ah - h) / 2.0) as i32, w as i32, h as i32)
}

/// A quarter turn to the left.
#[cfg(any(test, not(feature = "test-hook")))]
fn turned(b: &Bgra) -> Bgra {
    let mut out = Bgra::new(b.h, b.w);
    let (w, h) = (b.w as usize, b.h as usize);
    for x in 0..w {
        for y in 0..h {
            let (from, to) = ((y * w + (w - 1 - x)) * 4, (x * h + y) * 4);
            out.px[to..to + 4].copy_from_slice(&b.px[from..from + 4]);
        }
    }
    out
}

/// Asks where to print (this waits for the person), then prints in the background. `end`: false, it did not work.
#[cfg(not(feature = "test-hook"))]
pub fn run(owner: HWND, pic: Arc<Bgra>, end: impl FnOnce(bool) + Send + 'static) {
    use windows::Win32::{
        Foundation::{GlobalFree, HGLOBAL},
        Graphics::Gdi::DeleteDC,
        UI::Controls::Dialogs::*,
    };
    let mut pd = PRINTDLGEXW {
        lStructSize: size_of::<PRINTDLGEXW>() as u32,
        hwndOwner: owner,
        Flags: PD_RETURNDC | PD_NOSELECTION | PD_NOCURRENTPAGE | PD_NOPAGENUMS | PD_USEDEVMODECOPIESANDCOLLATE,
        nMinPage: 1,
        nMaxPage: 1,
        nCopies: 1,
        nStartPage: START_PAGE_GENERAL,
        ..Default::default()
    };
    let ok = unsafe { PrintDlgExW(&mut pd) }.is_ok();
    unsafe {
        for h in [pd.hDevMode, pd.hDevNames] {
            if h != HGLOBAL::default() {
                let _ = GlobalFree(Some(h));
            }
        }
    }
    if !ok || pd.dwResultAction != PD_RESULT_PRINT || pd.hDC.is_invalid() {
        if !pd.hDC.is_invalid() {
            unsafe {
                let _ = DeleteDC(pd.hDC);
            }
        }
        if !ok {
            end(false);
        }
        return;
    }
    let dc = pd.hDC.0 as isize;
    std::thread::spawn(move || end(page(dc, &pic)));
}

#[cfg(not(feature = "test-hook"))]
fn page(dc: isize, b: &Bgra) -> bool {
    use windows::{
        Win32::{
            Graphics::Gdi::*,
            Storage::Xps::{DOCINFOW, EndDoc, EndPage, StartDocW, StartPage},
        },
        core::w,
    };
    let dc = HDC(dc as _);
    unsafe {
        let (aw, ah) = (GetDeviceCaps(Some(dc), HORZRES) as f32, GetDeviceCaps(Some(dc), VERTRES) as f32);
        let dpi = GetDeviceCaps(Some(dc), LOGPIXELSX).max(72) as f32;
        let turn = (b.w > b.h && ah > aw) || (b.h > b.w && aw > ah);
        let own;
        // (only when it gains something: a small picture stays upright)
        let b = if turn && place(b.w as f32, b.h as f32, aw, ah, dpi).2 as f32 + 1.0 < b.w as f32 * dpi / 96.0 {
            own = turned(b);
            &own
        } else {
            b
        };
        let (x, y, w, h) = place(b.w as f32, b.h as f32, aw, ah, dpi);
        let info = DOCINFOW { cbSize: size_of::<DOCINFOW>() as i32, lpszDocName: w!("Plume Snap"), ..Default::default() };
        let mut ok = StartDocW(dc, &info) > 0;
        if ok {
            ok = StartPage(dc) > 0;
            if ok {
                let bi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: b.w as i32,
                        biHeight: -(b.h as i32),
                        biPlanes: 1,
                        biBitCount: 32,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                SetStretchBltMode(dc, HALFTONE);
                ok = StretchDIBits(dc, x, y, w, h, 0, 0, b.w as i32, b.h as i32, Some(b.px.as_ptr() as _), &bi, DIB_RGB_COLORS, SRCCOPY) != 0;
                ok &= EndPage(dc) > 0;
            }
            EndDoc(dc);
        }
        let _ = DeleteDC(dc);
        ok
    }
}

#[cfg(feature = "test-hook")]
pub fn run(_: HWND, pic: Arc<Bgra>, _: impl FnOnce(bool) + Send + 'static) {
    ASKED.with(|a| a.set((pic.w, pic.h)));
}
#[cfg(feature = "test-hook")]
thread_local! {
    /// The size of the last picture that would have been printed.
    pub static ASKED: std::cell::Cell<(u32, u32)> = const { std::cell::Cell::new((0, 0)) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placed_on_the_sheet() {
        // a small picture on A4 at 300 dpi: its natural size, in the middle
        assert_eq!(place(96.0, 96.0, 2400.0, 3300.0, 300.0), (1050, 1500, 300, 300));
        // a large one fills the width
        assert_eq!(place(4800.0, 2400.0, 2400.0, 3300.0, 300.0), (0, 1050, 2400, 1200));
    }

    #[test]
    fn a_quarter_turn() {
        let mut b = Bgra::new(3, 2);
        for (i, p) in b.px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *p = [i as u8; 4];
        }
        let t = turned(&b);
        assert_eq!((t.w, t.h), (2, 3));
        assert_eq!(t.px.as_chunks::<4>().0.iter().map(|p| p[0]).collect::<Vec<_>>(), [2, 5, 1, 4, 0, 3]);
    }
}
