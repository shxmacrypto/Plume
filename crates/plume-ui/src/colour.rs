//! Pictures in the colours of the screen: a photo that says it was taken in another colour space (Display P3 of a
//! phone, Adobe RGB of a camera, CMYK of a printer) is brought to sRGB, which is what the apps draw and write. And how
//! much is left to turn a photo to see it upright.

use windows::{
    Win32::{
        Graphics::Imaging::{
            GUID_ContainerFormatHeif, GUID_WICPixelFormat32bppBGRA, IWICBitmapDecoder, IWICBitmapFrameDecode, IWICBitmapSource, IWICColorContext,
            IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapPaletteTypeMedianCut, WICColorContextExifColorSpace, WICColorContextProfile,
        },
        System::Com::StructuredStorage::PROPVARIANT,
    },
    core::{Interface, w},
};

/// EXIF's colour spaces, as cameras write them.
const EXIF_SRGB: u32 = 1;
const EXIF_ADOBE_RGB: u32 = 2;
/// A profile is a few hundred bytes to a few megabytes (printers); past this it is not one.
const MAX_PROFILE: u32 = 32 << 20;

/// The pixels of `src` (a frame, or the same picture scaled) in sRGB, straight BGRA, by the colour profile that `frame`
/// carries. None when there is nothing to do: no profile, sRGB already, or a profile Windows cannot use (the
/// picture is then shown as it is, as before).
pub fn to_srgb(wic: &IWICImagingFactory, frame: &IWICBitmapFrameDecode, src: &IWICBitmapSource) -> Option<IWICBitmapSource> {
    // SAFETY: plain WIC calls on objects held for as long as they are used.
    unsafe {
        let from = context_of(wic, frame)?;
        let srgb = wic.CreateColorContext().ok()?;
        srgb.InitializeFromExifColorSpace(EXIF_SRGB).ok()?;
        let apply = |src: &IWICBitmapSource| -> Option<IWICBitmapSource> {
            let t = wic.CreateColorTransformer().ok()?;
            t.Initialize(src, &from, &srgb, &GUID_WICPixelFormat32bppBGRA).ok()?;
            // (some pixel formats are only refused once pixels are asked for)
            let (mut w, mut h) = (0, 0);
            t.GetSize(&mut w, &mut h).ok()?;
            let one = windows::Win32::Graphics::Imaging::WICRect { X: 0, Y: 0, Width: 1, Height: 1 };
            t.CopyPixels(&one, 4, &mut [0u8; 4]).ok()?;
            t.cast().ok()
        };
        // the pixels as they are (a CMYK profile needs CMYK pixels), else as BGRA
        apply(src).or_else(|| {
            let conv = wic.CreateFormatConverter().ok()?;
            conv.Initialize(src, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
            apply(&conv.cast().ok()?)
        })
    }
}

/// Does this picture carry a colour profile other than sRGB?
pub fn has_profile(wic: &IWICImagingFactory, frame: &IWICBitmapFrameDecode) -> bool {
    unsafe { context_of(wic, frame).is_some() }
}

/// How much is left to turn the picture that Windows decodes, as an EXIF orientation (1 to 8; 1: it is upright).
/// HEIC, HEIF and AVIF say how they are turned in their own way, which the decoder has already followed: what their EXIF
/// says is only a copy of it.
pub fn turn(dec: &IWICBitmapDecoder, frame: &IWICBitmapFrameDecode) -> u16 {
    unsafe {
        if dec.GetContainerFormat().is_ok_and(|f| f == GUID_ContainerFormatHeif) {
            return 1;
        }
        let Ok(r) = frame.GetMetadataQueryReader() else { return 1 };
        for name in [w!("System.Photo.Orientation"), w!("/app1/ifd/{ushort=274}"), w!("/ifd/{ushort=274}")] {
            let mut v = PROPVARIANT::default();
            if r.GetMetadataByName(name, &mut v).is_ok()
                && let Ok(o) = u16::try_from(&v)
            {
                return if (1..=8).contains(&o) { o } else { 1 };
            }
        }
        1
    }
}

/// The colour space the frame says it is in, when that is not sRGB: its profile first, else what EXIF says.
unsafe fn context_of(wic: &IWICImagingFactory, frame: &IWICBitmapFrameDecode) -> Option<IWICColorContext> {
    unsafe {
        let mut n = 0;
        frame.GetColorContexts(&mut [], &mut n).ok()?;
        let mut list: Vec<Option<IWICColorContext>> = (0..n.min(16)).map(|_| wic.CreateColorContext().ok()).collect();
        if list.is_empty() || list.iter().any(Option::is_none) {
            return None;
        }
        frame.GetColorContexts(&mut list, &mut n).ok()?;
        let list: Vec<IWICColorContext> = list.into_iter().flatten().take(n as usize).collect();
        for c in &list {
            if c.GetType().is_ok_and(|t| t == WICColorContextProfile) {
                let mut len = 0;
                let _ = c.GetProfileBytes(&mut [], &mut len);
                if len == 0 || len > MAX_PROFILE {
                    continue;
                }
                let mut bytes = vec![0u8; len as usize];
                c.GetProfileBytes(&mut bytes, &mut len).ok()?;
                return (!is_srgb(&bytes)).then(|| c.clone());
            }
        }
        list.into_iter().find(|c| c.GetType().is_ok_and(|t| t == WICColorContextExifColorSpace) && c.GetExifColorSpace().is_ok_and(|s| s == EXIF_ADOBE_RGB))
    }
}

/// Is this ICC profile sRGB, by its name ("sRGB IEC61966-2.1", "sRGB built-in"…)? Its pixels are then left as they are:
/// not one is rounded.
fn is_srgb(icc: &[u8]) -> bool {
    let u32_at = |i: usize| icc.get(i..i + 4).and_then(|b| b.try_into().ok()).map(u32::from_be_bytes);
    let count = u32_at(128).unwrap_or(0).min(100) as usize;
    let Some(desc) = (0..count).map(|k| 132 + k * 12).find(|&i| icc.get(i..i + 4) == Some(b"desc")) else { return false };
    let (Some(at), Some(len)) = (u32_at(desc + 4), u32_at(desc + 8)) else { return false };
    let Some(tag) = icc.get(at as usize..(at as usize).saturating_add(len as usize).min(icc.len())) else { return false };
    // plain letters (version 2) or UTF-16 (version 4): the zeros aside, the name reads the same
    let name: String = tag.iter().skip(8).filter(|b| b.is_ascii_graphic()).map(|b| b.to_ascii_lowercase() as char).collect();
    name.contains("srgb") && !name.contains("linear")
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::{
        Win32::{
            Foundation::{GENERIC_READ, GENERIC_WRITE},
            Graphics::Imaging::*,
            System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
        },
        core::HSTRING,
    };

    const P3: &[u8] = include_bytes!("../testdata/p3.icc");

    /// A PNG of one row holding `px` (BGRA), with that colour profile.
    unsafe fn png(wic: &IWICImagingFactory, path: &std::path::Path, px: &[[u8; 4]], icc: Option<&[u8]>) {
        unsafe {
            let stream = wic.CreateStream().unwrap();
            stream.InitializeFromFilename(&HSTRING::from(path), GENERIC_WRITE.0).unwrap();
            let enc = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()).unwrap();
            enc.Initialize(&stream, WICBitmapEncoderNoCache).unwrap();
            let mut f = None;
            enc.CreateNewFrame(&mut f, std::ptr::null_mut()).unwrap();
            let f = f.unwrap();
            f.Initialize(None).unwrap();
            f.SetSize(px.len() as u32, 1).unwrap();
            let mut fmt = GUID_WICPixelFormat32bppBGRA;
            f.SetPixelFormat(&mut fmt).unwrap();
            if let Some(icc) = icc {
                let c = wic.CreateColorContext().unwrap();
                c.InitializeFromMemory(icc).unwrap();
                f.SetColorContexts(&[Some(c)]).unwrap();
            }
            f.WritePixels(1, px.len() as u32 * 4, px.as_flattened()).unwrap();
            f.Commit().unwrap();
            enc.Commit().unwrap();
        }
    }

    /// Two pictures of 64 x 32, red on the left, that say they are to be turned a quarter to the right: a TIFF is still
    /// to be turned, an AVIF comes out of Windows already turned.
    #[test]
    fn a_heif_picture_is_already_turned_and_a_tiff_is_not() {
        let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata");
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap();
            for (name, left, size) in [("turned.tif", 6, (64, 32)), ("turned.avif", 1, (32, 64))] {
                let file = HSTRING::from(data.join(name).as_path());
                let d = match wic.CreateDecoderFromFilename(&file, None, GENERIC_READ, WICDecodeMetadataCacheOnDemand) {
                    Err(_) if name.ends_with("avif") => {
                        println!("skipped: this PC has no AVIF codec");
                        continue;
                    }
                    d => d.unwrap(),
                };
                let f = d.GetFrame(0).unwrap();
                let (mut w, mut h) = (0, 0);
                f.GetSize(&mut w, &mut h).unwrap();
                assert_eq!((turn(&d, &f), (w, h)), (left, size), "{name}");
            }
        }
    }

    #[test]
    fn a_picture_in_display_p3_is_brought_to_srgb_and_one_without_a_profile_is_left_alone() {
        let dir = std::env::temp_dir().join(format!("plume-ui-colour-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap();
            let px = [[50, 100, 200, 255], [90, 180, 60, 255], [128, 128, 128, 255], [50, 100, 200, 128]];
            let frame = |p: &std::path::Path| {
                let d = wic.CreateDecoderFromFilename(&HSTRING::from(p), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).unwrap();
                d.GetFrame(0).unwrap()
            };
            let p = dir.join("p3.png");
            png(&wic, &p, &px, Some(P3));
            let f = frame(&p);
            assert!(has_profile(&wic, &f));
            let s = to_srgb(&wic, &f, &f.cast().unwrap()).expect("a profile to apply");
            let mut got = [0u8; 16];
            s.CopyPixels(std::ptr::null(), 16, &mut got).unwrap();
            // worked out by hand from the two spaces' primaries
            for (i, want) in [[31, 93, 215, 255], [78, 183, 0, 255], [128, 128, 128, 255], [31, 93, 215, 128]].iter().enumerate() {
                for k in 0..4 {
                    assert!((got[i * 4 + k] as i32 - want[k]).abs() <= 2, "pixel {i}: {:?}, not {want:?}", &got[i * 4..i * 4 + 4]);
                }
            }
            let p = dir.join("plain.png");
            png(&wic, &p, &px, None);
            let f = frame(&p);
            assert!(!has_profile(&wic, &f) && to_srgb(&wic, &f, &f.cast().unwrap()).is_none());
        }
        // an sRGB profile, by its name
        let mut srgb = P3.to_vec();
        let at = srgb.windows(13).position(|w| w == b"Plume test P3").unwrap();
        srgb[at..at + 13].copy_from_slice(b"sRGB IEC61966");
        assert!(is_srgb(&srgb) && !is_srgb(P3) && !is_srgb(b"not a profile"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
