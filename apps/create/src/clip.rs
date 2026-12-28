//! The Windows clipboard. A copy puts the picture there twice: as PNG (it keeps transparency; what most apps read
//! first) and as a 32-bit DIB (for the apps that only know that). A paste takes, in this order, a PNG, a DIB (any of
//! its forms, through WIC) or files copied in File Explorer.

use crate::engine::{img::Img, png};
use std::path::PathBuf;
use windows::{
    Win32::{
        Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND},
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
                RegisterClipboardFormatW, SetClipboardData,
            },
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
        },
        UI::Shell::{DragQueryFileW, HDROP},
    },
    core::w,
};

const CF_DIB: u32 = 8;
const CF_HDROP: u32 = 15;
const CF_DIBV5: u32 = 17;

/// What a paste found.
pub enum Pasted {
    Picture(Img),
    Files(Vec<PathBuf>),
    /// No picture and no file (text only, or empty).
    Nothing,
}

/// A build driven by a test has a clipboard of its own, in memory: the person's is neither read nor written.
#[cfg(feature = "test-hook")]
static PRETEND: std::sync::Mutex<(u32, Option<Img>)> = std::sync::Mutex::new((1, None));

#[cfg(feature = "test-hook")]
fn pretend() -> Option<std::sync::MutexGuard<'static, (u32, Option<Img>)>> {
    std::env::var_os("PLUME_CREATE_TEST_PORT").map(|_| PRETEND.lock().unwrap_or_else(|e| e.into_inner()))
}

/// The clipboard's change counter: a copy of ours is still there while it has not moved.
pub fn sequence() -> u32 {
    #[cfg(feature = "test-hook")]
    if let Some(p) = pretend() {
        return p.0;
    }
    unsafe { GetClipboardSequenceNumber() }
}

fn png_format() -> u32 {
    unsafe { RegisterClipboardFormatW(w!("PNG")) }
}

/// The picture as a clipboard DIB: a BITMAPINFOHEADER, 32 bits a pixel (blue, green, red, alpha), rows from the bottom.
pub fn to_dib(img: &Img) -> Vec<u8> {
    let row = img.w as usize * 4;
    let mut out = Vec::with_capacity(40 + img.data.len());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(img.w as i32).to_le_bytes());
    out.extend_from_slice(&(img.h as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    out.extend_from_slice(&(img.data.len() as u32).to_le_bytes());
    out.extend_from_slice(&[0u8; 16]); // resolution, colours
    for y in (0..img.h as usize).rev() {
        for p in img.data[y * row..(y + 1) * row].as_chunks::<4>().0 {
            out.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
    }
    out
}

/// A clipboard DIB (a BITMAPINFO, then the pixels) as a BMP file, which WIC reads in all its forms: the file header
/// says where the pixels start (after the header, the colour masks and the colour table).
pub fn dib_to_bmp(dib: &[u8]) -> Option<Vec<u8>> {
    let u32_at = |o: usize| dib.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let u16_at = |o: usize| dib.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let header = u32_at(0)? as usize;
    if !(12..=124).contains(&header) || dib.len() <= header {
        return None;
    }
    let (bits, compression, used) = if header == 12 { (u16_at(10)? as u32, 0, 0) } else { (u16_at(14)? as u32, u32_at(16)?, u32_at(32)?) };
    let masks = match (header, compression) {
        (40, 3) => 12, // BI_BITFIELDS after a plain header
        (40, 6) => 16, // BI_ALPHABITFIELDS
        _ => 0,
    };
    let entry = if header == 12 { 3 } else { 4 };
    let colours = if used > 0 && used <= 256 {
        used as usize
    } else if bits <= 8 {
        1usize << bits
    } else {
        0
    };
    let offset = 14 + header + masks + colours * entry;
    let mut out = Vec::with_capacity(14 + dib.len());
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&((14 + dib.len()) as u32).to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&(offset as u32).to_le_bytes());
    out.extend_from_slice(dib);
    Some(out)
}

/// A DIB whose alpha is zero everywhere (most apps leave that byte empty) is meant to be seen: opaque.
fn opaque_if_no_alpha(img: &mut Img) {
    if img.data.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        for p in img.data.as_chunks_mut::<4>().0 {
            p[3] = 255;
        }
    }
}

/// Pixels of a clipboard DIB (at most `max` pixels on the long side).
pub fn decode_dib(dib: &[u8], max: u32) -> Option<Img> {
    let mut img = crate::wic::decode_bytes(&dib_to_bmp(dib)?, max)?;
    opaque_if_no_alpha(&mut img);
    Some(img)
}

/// Global memory holding `data`, for SetClipboardData (which then owns it).
fn global(data: &[u8]) -> Option<HGLOBAL> {
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE, data.len().max(1)).ok()?;
        let p = GlobalLock(mem) as *mut u8;
        if p.is_null() {
            let _ = GlobalFree(Some(mem));
            return None;
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
        let _ = GlobalUnlock(mem);
        Some(mem)
    }
}

/// The clipboard, opened for this window for as long as the value lives (a few tries: another app may hold it).
struct Open;

impl Open {
    fn new(hwnd: HWND) -> Option<Open> {
        for _ in 0..10 {
            if unsafe { OpenClipboard(Some(hwnd)) }.is_ok() {
                return Some(Open);
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        None
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

/// Puts a format on the open clipboard.
fn put(format: u32, data: &[u8]) -> bool {
    let Some(mem) = global(data) else { return false };
    unsafe {
        if SetClipboardData(format, Some(HANDLE(mem.0))).is_ok() {
            true
        } else {
            let _ = GlobalFree(Some(mem));
            false
        }
    }
}

/// Puts a picture on the clipboard (PNG and DIB). Returns the clipboard's change counter after it, or None when the
/// clipboard could not be had.
pub fn copy(hwnd: HWND, img: &Img) -> Option<u32> {
    #[cfg(feature = "test-hook")]
    if let Some(mut p) = pretend() {
        *p = (p.0 + 1, Some(img.clone()));
        return Some(p.0);
    }
    let png_bytes = png::encode_rgba(img);
    let dib = to_dib(img);
    let _open = Open::new(hwnd)?;
    unsafe {
        let _ = EmptyClipboard();
    }
    let ok = put(png_format(), &png_bytes) | put(CF_DIB, &dib);
    // a test build keeps its copies out of clipboard histories (Plume Clipboard, Windows' own)
    #[cfg(feature = "test-hook")]
    unsafe {
        put(RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")), &[0]);
        put(RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")), &[0; 4]);
        put(RegisterClipboardFormatW(w!("CanUploadToCloudClipboard")), &[0; 4]);
    }
    drop(_open);
    ok.then(sequence)
}

/// The bytes of a format on the open clipboard.
fn get(format: u32) -> Option<Vec<u8>> {
    unsafe {
        if IsClipboardFormatAvailable(format).is_err() {
            return None;
        }
        let h = GetClipboardData(format).ok()?;
        let mem = HGLOBAL(h.0);
        let n = GlobalSize(mem);
        let p = GlobalLock(mem) as *const u8;
        if p.is_null() || n == 0 {
            return None;
        }
        let out = std::slice::from_raw_parts(p, n).to_vec();
        let _ = GlobalUnlock(mem);
        Some(out)
    }
}

/// The files of a CF_HDROP on the open clipboard.
fn files() -> Option<Vec<PathBuf>> {
    unsafe {
        if IsClipboardFormatAvailable(CF_HDROP).is_err() {
            return None;
        }
        let h = GetClipboardData(CF_HDROP).ok()?;
        let drop = HDROP(h.0);
        let n = DragQueryFileW(drop, u32::MAX, None);
        let list: Vec<PathBuf> = (0..n)
            .filter_map(|i| {
                let mut name = vec![0u16; DragQueryFileW(drop, i, None) as usize + 1];
                let len = (DragQueryFileW(drop, i, Some(&mut name)) as usize).min(name.len());
                (len > 0).then(|| PathBuf::from(String::from_utf16_lossy(&name[..len])))
            })
            .collect();
        (!list.is_empty()).then_some(list)
    }
}

/// What the clipboard holds that Plume Create can use (pictures at most `max` pixels on the long side). None when the
/// clipboard could not be had.
pub fn paste(hwnd: HWND, max: u32) -> Option<Pasted> {
    #[cfg(feature = "test-hook")]
    if let Some(p) = pretend() {
        return Some(p.1.clone().map_or(Pasted::Nothing, Pasted::Picture));
    }
    let open = Open::new(hwnd)?;
    let png_bytes = get(png_format());
    // (also when there is a PNG: it may be one WIC cannot read)
    let dib = get(CF_DIBV5).or_else(|| get(CF_DIB));
    let list = if png_bytes.is_none() && dib.is_none() { files() } else { None };
    // decoding takes time: the clipboard is let go first
    drop(open);
    if let Some(b) = png_bytes
        && let Some(img) = crate::wic::decode_bytes(&b, max)
    {
        return Some(Pasted::Picture(img));
    }
    if let Some(d) = dib
        && let Some(img) = decode_dib(&d, max)
    {
        return Some(Pasted::Picture(img));
    }
    Some(match list {
        Some(l) => Pasted::Files(l),
        None => Pasted::Nothing,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn com() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
    }

    fn sample() -> Img {
        let mut img = Img::new(33, 17);
        for y in 0..17 {
            for x in 0..33 {
                img.set(x, y, [(x * 7) as u8, (y * 15) as u8, 200, 255]);
            }
        }
        img
    }

    #[test]
    fn dib_round_trip() {
        com();
        let img = sample();
        let dib = to_dib(&img);
        assert_eq!(dib.len(), 40 + 33 * 17 * 4);
        let back = decode_dib(&dib, 8192).unwrap();
        assert_eq!((back.w, back.h), (33, 17));
        assert_eq!(back.data, img.data);
        // the same as a picture the clipboard's PNG would carry
        assert_eq!(crate::wic::decode_bytes(&png::encode_rgba(&img), 8192).unwrap().data, img.data);
    }

    #[test]
    fn foreign_dibs() {
        com();
        // 24 bits, rows padded to 4 bytes, from the bottom (what many apps put)
        let (w, h) = (5u32, 3u32);
        let stride = (w as usize * 3).div_ceil(4) * 4;
        let mut dib = Vec::new();
        dib.extend_from_slice(&40u32.to_le_bytes());
        dib.extend_from_slice(&(w as i32).to_le_bytes());
        dib.extend_from_slice(&(h as i32).to_le_bytes());
        dib.extend_from_slice(&1u16.to_le_bytes());
        dib.extend_from_slice(&24u16.to_le_bytes());
        dib.extend_from_slice(&[0u8; 24]);
        for y in (0..h).rev() {
            let mut row = vec![0u8; stride];
            for x in 0..w as usize {
                // blue, green, red: red on the top row, green below, blue at the bottom
                row[x * 3..x * 3 + 3].copy_from_slice(match y {
                    0 => &[0, 0, 255],
                    1 => &[0, 255, 0],
                    _ => &[255, 0, 0],
                });
            }
            dib.extend_from_slice(&row);
        }
        let img = decode_dib(&dib, 8192).unwrap();
        assert_eq!((img.w, img.h), (5, 3));
        assert_eq!(img.get(2, 0), [255, 0, 0, 255]);
        assert_eq!(img.get(2, 1), [0, 255, 0, 255]);
        assert_eq!(img.get(2, 2), [0, 0, 255, 255]);
        // 32 bits with an empty alpha byte: opaque, not invisible
        let mut clear = sample();
        clear.data.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 0);
        let back = decode_dib(&to_dib(&clear), 8192).unwrap();
        assert!(back.data.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
        assert_eq!(back.get(4, 4)[..3], [28, 60, 200]);
        // damaged: refused, never read past the end
        assert!(decode_dib(b"junk", 8192).is_none());
        assert!(decode_dib(&dib[..30], 8192).is_none());
        assert!(dib_to_bmp(&[124, 0, 0, 0]).is_none());
        // a big picture is brought down like an opened one
        let big = Img::new(300, 40);
        let small = decode_dib(&to_dib(&big), 100).unwrap();
        assert_eq!((small.w, small.h), (100, 13));
    }
}
