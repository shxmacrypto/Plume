//! The small picture of a file (a photo, a video, a PDF), as Windows makes it for its own folders: asked on a thread
//! of its own, kept as pixels.

use std::{collections::HashMap, path::Path, path::PathBuf, rc::Rc, sync::mpsc};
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

/// The size asked for at least, in pixels.
const ASK: u32 = 112;

/// The size a picture needs to be sharp on the window, where the biggest is on a plate of 64 DIP (`scale`: 1.0 at 100 %).
pub fn needed(scale: f32) -> u32 {
    ASK.max((64.0 * scale).ceil() as u32)
}

/// How many pictures are kept at most, but for those the window shows now.
const KEPT_MAX: usize = 100;

struct Kept {
    /// None: asked, or there is none.
    pix: Option<Rc<Pix>>,
    /// The image of the window that used it last.
    drawn: u64,
}

/// The pictures of received files in memory, by line of the history: those drawn lately. One let go is asked again when
/// its line is drawn again.
#[derive(Default)]
pub struct Shelf {
    kept: HashMap<u64, Kept>,
    image: u64,
    gone: Vec<u64>,
}

impl Shelf {
    /// A new image of the window begins. Returns the lines whose picture the graphics card can forget too.
    pub fn next_image(&mut self) -> Vec<u64> {
        self.image += 1;
        std::mem::take(&mut self.gone)
    }

    /// The picture of a line, drawn now. None: never asked, or let go.
    pub fn look(&mut self, id: u64) -> Option<Option<Rc<Pix>>> {
        let k = self.kept.get_mut(&id)?;
        k.drawn = self.image;
        Some(k.pix.clone())
    }

    /// The picture of a line is being asked. The one not drawn for the longest time gives way (never one of this image: it
    /// would be asked again at the next one, without end).
    pub fn asked(&mut self, id: u64) {
        self.kept.insert(id, Kept { pix: None, drawn: self.image });
        while self.kept.len() > KEPT_MAX {
            let Some((&old, _)) = self.kept.iter().filter(|(_, k)| k.drawn < self.image).min_by_key(|(_, k)| k.drawn) else { return };
            self.kept.remove(&old);
            self.gone.push(old);
        }
    }

    /// A picture arrives. It is dropped if its line went meanwhile.
    pub fn arrives(&mut self, id: u64, pix: Pix) {
        if let Some(k) = self.kept.get_mut(&id) {
            k.pix = Some(Rc::new(pix));
        }
    }

    /// Lines were taken off the history: their pictures go.
    pub fn keep(&mut self, there: impl Fn(u64) -> bool) {
        let gone = &mut self.gone;
        self.kept.retain(|id, _| {
            let stays = there(*id);
            if !stays {
                gone.push(*id);
            }
            stays
        });
    }

    /// How many pictures are in memory (tests).
    #[cfg(any(test, feature = "test-hook"))]
    pub fn count(&self) -> usize {
        self.kept.values().filter(|k| k.pix.is_some()).count()
    }
}

/// The files Windows usually has a picture for (the others show their icon, without asking).
pub fn pictured(p: &Path) -> bool {
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    matches!(
        ext.as_str(),
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "heic" | "heif" | "avif" | "mp4" | "m4v" | "mov" | "avi" | "mkv" | "webm" | "pdf"
    )
}

/// A thread that answers `ask(id, file, size)` through `done`, one file after the other, until the sender is dropped.
pub fn worker(done: impl Fn(u64, Option<Pix>) + Send + 'static) -> mpsc::Sender<(u64, PathBuf, u32)> {
    let (tx, rx) = mpsc::channel::<(u64, PathBuf, u32)>();
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        while let Ok((id, path, size)) = rx.recv() {
            done(id, picture(&path, size));
        }
    });
    tx
}

fn picture(path: &Path, size: u32) -> Option<Pix> {
    unsafe {
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path), None::<&IBindCtx>).ok()?;
        let bmp = item.GetImage(SIZE { cx: size as i32, cy: size as i32 }, SIIGBF_BIGGERSIZEOK | SIIGBF_THUMBNAILONLY).ok()?;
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
        ok.then(|| smaller(Pix { w, h, data: premultiply(data) }, size))
    }
}

/// Windows often gives a picture of 256 pixels, whatever is asked: halved while it stays as big as asked.
fn smaller(mut p: Pix, size: u32) -> Pix {
    while p.w.max(p.h) >= 2 * size && p.w.min(p.h) >= 2 {
        let (w, h, row) = (p.w / 2, p.h / 2, p.w as usize * 4);
        let mut data = Vec::with_capacity(w as usize * h as usize * 4);
        for y in 0..h as usize {
            for x in 0..w as usize {
                let at = 2 * y * row + 8 * x;
                for c in at..at + 4 {
                    let four = p.data[c] as u16 + p.data[c + 4] as u16 + p.data[c + row] as u16 + p.data[c + row + 4] as u16;
                    data.push(((four + 2) / 4) as u8);
                }
            }
        }
        p = Pix { w, h, data };
    }
    p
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

    fn dot() -> Pix {
        Pix { w: 1, h: 1, data: vec![255; 4] }
    }

    #[test]
    fn only_the_pictures_drawn_lately_stay_in_memory() {
        let mut s = Shelf::default();
        // a thousand photos, each shown on the card as it comes
        for id in 0..1000 {
            s.next_image();
            assert!(s.look(id).is_none());
            s.asked(id);
            assert_eq!(s.look(id), Some(None), "asked once, not at every image");
            s.arrives(id, dot());
            assert!(s.count() <= KEPT_MAX, "{}", s.count());
        }
        assert_eq!((s.count(), s.kept.len()), (KEPT_MAX, KEPT_MAX));
        // the last one let go is forgotten by the graphics card too, and asked again if it is shown again
        assert_eq!(s.next_image(), [1000 - KEPT_MAX as u64 - 1]);
        assert!(s.next_image().is_empty());
        assert!(s.look(0).is_none());
        // a window tall enough for more lines than that: all of them stay, none is asked twice
        s.next_image();
        for id in 2000..2000 + 3 * KEPT_MAX as u64 {
            s.asked(id);
        }
        s.next_image();
        assert!((2000..2000 + 3 * KEPT_MAX as u64).all(|id| s.look(id).is_some()));
    }

    #[test]
    fn a_line_taken_off_the_history_takes_its_picture_with_it() {
        let mut s = Shelf::default();
        for id in 1..=5 {
            s.asked(id);
            s.arrives(id, dot());
        }
        s.asked(6);
        s.keep(|id| id == 3);
        assert_eq!((s.count(), s.look(3).is_some()), (1, true));
        // the answer of the one still asked comes after: it is not kept
        s.arrives(6, dot());
        assert_eq!(s.count(), 1);
        let mut gone = s.next_image();
        gone.sort();
        assert_eq!(gone, [1, 2, 4, 5, 6]);
    }

    #[test]
    fn a_picture_is_no_bigger_than_needed() {
        let at = |scale: f32, w: u32, h: u32| {
            let p = smaller(Pix { w, h, data: vec![200; (w * h * 4) as usize] }, needed(scale));
            assert!(p.data.len() == (p.w * p.h * 4) as usize && p.data.iter().all(|b| *b == 200));
            (p.w, p.h)
        };
        let of = |w, h| at(1.0, w, h);
        assert_eq!([of(256, 192), of(1024, 767), of(112, 80), of(150, 200)], [(128, 96), (128, 95), (112, 80), (150, 200)]);
        assert_eq!([of(256, 1), of(0, 0)], [(256, 1), (0, 0)]);
        // a screen at 200 % needs 128 pixels, one at 300 % needs 192: never less than that when Windows gave more
        assert_eq!([at(2.0, 256, 192), at(3.0, 256, 192), at(3.0, 1024, 768)], [(128, 96), (256, 192), (256, 192)]);
        // four pixels become their mean
        let mut data = vec![0; 256 * 2 * 4];
        data[..4].copy_from_slice(&[100, 40, 0, 255]);
        data[4..8].copy_from_slice(&[20, 40, 0, 255]);
        assert_eq!(smaller(Pix { w: 256, h: 2, data }, ASK).data[..4], [30, 20, 0, 128]);
    }

    #[test]
    fn a_photo_without_transparency_is_opaque() {
        assert_eq!(premultiply(vec![10, 20, 30, 0, 1, 2, 3, 0]), [10, 20, 30, 255, 1, 2, 3, 255]);
        // half transparent: the colours are multiplied, and a clear pixel stays clear
        assert_eq!(premultiply(vec![200, 100, 0, 128, 9, 9, 9, 0]), [100, 50, 0, 128, 0, 0, 0, 0]);
    }
}
