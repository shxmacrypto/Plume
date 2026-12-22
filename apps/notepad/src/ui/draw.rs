//! What the kit has not: the logo and Plume Notepad's icons.

use plume_ui::{Color, Theme, icons::Icon, icons::Part, parts};
use windows::{
    Win32::{
        Graphics::Imaging::{
            CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource, IWICImagingFactory, WICBitmapCacheOnLoad, WICBitmapDitherTypeNone,
            WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
        },
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IStream},
    },
    core::Interface,
};

pub const LOGO: &[u8] = include_bytes!("../../../../assets/brand/plume-notepad-256.png");
pub const LOGO_KEY: u64 = 1 << 61;

/// A PNG as a bitmap Direct2D can draw.
pub fn drawable(png: &[u8]) -> Option<IWICBitmapSource> {
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = f.CreateStream().ok()?;
        stream.InitializeFromMemory(png).ok()?;
        let s: IStream = stream.cast().ok()?;
        let dec = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnLoad).ok()?;
        let frame = dec.GetFrame(0).ok()?;
        let conv = f.CreateFormatConverter().ok()?;
        conv.Initialize(&frame, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let bmp = f.CreateBitmapFromSource(&conv, WICBitmapCacheOnLoad).ok()?;
        bmp.cast().ok()
    }
}

/// The accent as text or a small icon, readable on the window's background.
pub fn accent_ink(t: &Theme) -> Color {
    parts::readable(t.accent, t.bg)
}

/// Plume Notepad's icons (16 × 16, like Plume's).
pub mod ic {
    use super::*;
    use Part::{C, P, R};

    macro_rules! icons {
        ($($id:ident = [$($part:expr),+ $(,)?];)+) => {
            $(pub const $id: Icon = Icon { name: concat!("np_", stringify!($id)), vb: 16.0, parts: &[$($part),+] };)+
        };
    }

    icons! {
        NEW = [P("M4.5 2.5h4.8l2.7 2.7v8.3H4.5z"), P("M9.3 2.5v2.7H12")];
        SAVE = [R(2.5, 2.5, 11.0, 11.0, 2.0), P("M5.2 2.5v3.2h5.3V2.5"), P("M5.2 13.5V9.6h5.6v3.9")];
        UNDO = [P("M3 7h6.5a3.5 3.5 0 0 1 0 7H7"), P("M5.5 4.5 3 7l2.5 2.5")];
        REDO = [P("M13 7H6.5a3.5 3.5 0 0 0 0 7H9"), P("M10.5 4.5 13 7l-2.5 2.5")];
        REPLACE = [P("M3 5.5h9.5l-2.2-2.2"), P("M13 10.5H3.5l2.2 2.2")];
        WRAP = [P("M2.5 3.5h11"), P("M2.5 7.5h9a2.2 2.2 0 0 1 0 4.4H8"), P("M9.6 10.3 8 11.9l1.6 1.6"), P("M2.5 11.9h3")];
        LINES = [P("M6.5 4h7"), P("M6.5 8h7"), P("M6.5 12h7"), P("M3 13V3.4"), P("M1.6 4.9 3 3.4l1.4 1.5")];
        TABS = [R(2.5, 5.5, 8.0, 8.0, 1.6), P("M5.5 2.5H12a1.5 1.5 0 0 1 1.5 1.5v6.5")];
        PAD = [P("M3.2 2.5h9.6a.7.7 0 0 1 .7.7v6.3l-4 4H3.2a.7.7 0 0 1-.7-.7V3.2a.7.7 0 0 1 .7-.7z"), P("M13.5 9.5H10a.5.5 0 0 0-.5.5v3.5")];
        CASE = [P("M2 12 5 4l3 8M3 9.5h4"), P("M13.6 7.2V12M13.6 9.6a2 2.2 0 1 1-4 0 2 2.2 0 0 1 4 0z")];
        WORD = [P("M2.5 6v5.5h11V6"), P("M5.5 5.5v2.6h5V5.5")];
        PALETTE = [P("M8 2.5a5.5 5.5 0 1 0 0 11c1 0 1.3-.8.9-1.5-.5-.9 0-1.9 1-1.9h1.3A2.3 2.3 0 0 0 13.5 7.8 5.5 5.5 0 0 0 8 2.5z"), C(5.3, 7.2, 0.5), C(7.6, 5.0, 0.5), C(10.4, 5.8, 0.5)];
        ARROW_UP = [P("M8 13V3.5M4 7.5 8 3.5l4 4")];
        ARROW_DOWN = [P("M8 3v9.5M4 8.5l4 4 4-4")];
    }
}
