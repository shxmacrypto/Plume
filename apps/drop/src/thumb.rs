//! The small picture of a file (a photo, a video, a PDF), as Windows makes it for its own folders: asked on a thread
//! of its own, kept as pixels.

use std::{path::Path, path::PathBuf, sync::mpsc};
use windows::{
    Win32::{
        Foundation::SIZE,
        Graphics::Gdi::{
            BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDIBits, GetObjectW, HGDIOBJ,
        },
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, IBindCtx},
        UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_THUMBNAILONLY},
    },
    core::HSTRING,
};

/// Premultiplied BGRA pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Pix {
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

/// The size asked for, in pixels (sharp at 72 DIP and 150 %).
const ASK: i32 = 112;

/// The files Windows usually has a picture for (the others show their icon, without asking).
pub fn pictured(p: &Path) -> bool {
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    matches!(
        ext.as_str(),
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "heic" | "heif" | "avif" | "mp4" | "m4v" | "mov" | "avi" | "mkv" | "webm" | "pdf"
    )
}

/// A thread that answers `ask(id, file)` through `done`, one file after the other, until the sender is dropped.
pub fn worker(done: impl Fn(u64, Option<Pix>) + Send + 'static) -> mpsc::Sender<(u64, PathBuf)> {
    let (tx, rx) = mpsc::channel::<(u64, PathBuf)>();
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        while let Ok((id, path)) = rx.recv() {
            done(id, picture(&path));
        }
    });
    tx
}

fn picture(path: &Path) -> Option<Pix> {
    unsafe {
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path), None::<&IBindCtx>).ok()?;
        let bmp = item.GetImage(SIZE { cx: ASK, cy: ASK }, SIIGBF_BIGGERSIZEOK | SIIGBF_THUMBNAILONLY).ok()?;
        let mut bm = BITMAP::default();
        let got = GetObjectW(HGDIOBJ(bmp.0), size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut _));
        let (w, h) = (bm.bmWidth.max(0) as u32, bm.bmHeight.max(0) as u32);
        let mut data = vec![0u8; w as usize * h as usize * 4];
        let ok = got != 0 && w > 0 && h > 0 && {
            let dc = CreateCompatibleDC(None);
            let mut bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32), // from the top
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let lines = GetDIBits(dc, bmp, 0, h, Some(data.as_mut_ptr() as _), &mut bi, DIB_RGB_COLORS);
            let _ = DeleteDC(dc);
            lines as u32 == h
        };
        let _ = DeleteObject(HGDIOBJ(bmp.0));
        ok.then(|| Pix { w, h, data: premultiply(data) })
    }
}

/// A photo often comes with no transparency at all (alpha 0 everywhere): it is opaque.
fn premultiply(mut data: Vec<u8>) -> Vec<u8> {
    let (px, _) = data.as_chunks_mut::<4>();
    if px.iter().all(|p| p[3] == 0) {
        px.iter_mut().for_each(|p| p[3] = 255);
    } else {
        for p in px {
            let a = p[3] as u32;
            for c in &mut p[..3] {
                *c = ((*c as u32 * a + 127) / 255) as u8;
            }
        }
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn which_files_have_a_picture() {
        for yes in ["a.JPG", "b.heic", "c.mp4", "d.pdf"] {
            assert!(pictured(Path::new(yes)), "{yes}");
        }
        for no in ["a", "b.zip", "c.exe", "d.txt", "jpg"] {
            assert!(!pictured(Path::new(no)), "{no}");
        }
    }

    #[test]
    fn a_photo_without_transparency_is_opaque() {
        assert_eq!(premultiply(vec![10, 20, 30, 0, 1, 2, 3, 0]), [10, 20, 30, 255, 1, 2, 3, 255]);
        // half transparent: the colours are multiplied, and a clear pixel stays clear
        assert_eq!(premultiply(vec![200, 100, 0, 128, 9, 9, 9, 0]), [100, 50, 0, 128, 0, 0, 0, 0]);
    }
}
