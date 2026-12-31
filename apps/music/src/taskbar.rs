//! The buttons under the window's preview in the taskbar (previous, play or pause, next, the mini player): the song is driven from
//! there without bringing Plume Music forward. Their pictures are drawn here, at the size the screen asks for, light
//! or dark like the taskbar.

use crate::i18n::tr;
use plume_ui::Window;
use std::time::{Duration, Instant};
use windows::{
    Win32::{
        Foundation::{HWND, WPARAM},
        Graphics::Gdi::{BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS, DeleteObject, HGDIOBJ},
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
        },
        UI::{
            HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
            Shell::{ITaskbarList3, THB_FLAGS, THB_ICON, THB_TOOLTIP, THBF_DISABLED, THBF_ENABLED, THBN_CLICKED, THUMBBUTTON, TaskbarList},
            WindowsAndMessaging::{CreateIconIndirect, DestroyIcon, HICON, ICONINFO, RegisterWindowMessageW, SM_CXSMICON, WM_COMMAND},
        },
    },
    core::w,
};

pub const PREV: u32 = 0x5001;
pub const PLAY: u32 = 0x5002;
pub const NEXT: u32 = 0x5003;
pub const MINI: u32 = 0x5004;

/// The message Windows sends when the taskbar made (or made again, after Explorer restarted) the window's button:
/// only then can buttons be given.
pub fn created_msg() -> u32 {
    unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated")) }
}

/// A click on one of the buttons, from a window message.
pub fn clicked(msg: u32, wp: WPARAM) -> Option<u32> {
    let (id, code) = ((wp.0 & 0xffff) as u32, ((wp.0 >> 16) & 0xffff) as u32);
    (msg == WM_COMMAND && code == THBN_CLICKED && (PREV..=MINI).contains(&id)).then_some(id)
}

#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Prev,
    Play,
    Pause,
    Next,
    Mini,
}

const ICONS: [Shape; 5] = [Shape::Prev, Shape::Play, Shape::Pause, Shape::Next, Shape::Mini];

/// The shape, as convex pieces in a 16 by 16 box.
fn pieces(s: Shape) -> Vec<Vec<(f32, f32)>> {
    let bar = |x0: f32, x1: f32, y0: f32, y1: f32| vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
    match s {
        // (on whole pixels at the smallest size, 16: straight sides stay sharp)
        Shape::Play => vec![vec![(4.0, 2.5), (13.0, 8.0), (4.0, 13.5)]],
        Shape::Pause => vec![bar(3.0, 7.0, 3.0, 13.0), bar(9.0, 13.0, 3.0, 13.0)],
        Shape::Next => vec![vec![(2.0, 3.0), (10.0, 8.0), (2.0, 13.0)], bar(11.0, 13.0, 3.0, 13.0)],
        // (a window, and the small one in its corner)
        Shape::Mini => {
            vec![bar(2.0, 14.0, 3.0, 4.0), bar(2.0, 3.0, 3.0, 12.0), bar(2.0, 7.0, 11.0, 12.0), bar(13.0, 14.0, 3.0, 7.0), bar(8.0, 14.0, 8.0, 13.0)]
        }
        Shape::Prev => vec![vec![(14.0, 3.0), (6.0, 8.0), (14.0, 13.0)], bar(3.0, 5.0, 3.0, 13.0)],
    }
}

fn inside(poly: &[(f32, f32)], x: f32, y: f32) -> bool {
    let mut sign = 0.0f32;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let cross = (b.0 - a.0) * (y - a.1) - (b.1 - a.1) * (x - a.0);
        if cross != 0.0 {
            if sign != 0.0 && cross.signum() != sign {
                return false;
            }
            sign = cross.signum();
        }
    }
    true
}

/// The shape at `size` pixels: how much of each pixel it covers (0 to 255), 16 samples a pixel.
fn coverage(s: Shape, size: usize) -> Vec<u8> {
    let polys = pieces(s);
    let k = 16.0 / size as f32;
    let mut out = vec![0u8; size * size];
    for py in 0..size {
        for px in 0..size {
            let mut n = 0u32;
            for sy in 0..4 {
                for sx in 0..4 {
                    let (x, y) = ((px as f32 + (sx as f32 + 0.5) / 4.0) * k, (py as f32 + (sy as f32 + 0.5) / 4.0) * k);
                    n += polys.iter().any(|p| inside(p, x, y)) as u32;
                }
            }
            out[py * size + px] = (n * 255 / 16) as u8;
        }
    }
    out
}

struct Icon(HICON);
impl Drop for Icon {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyIcon(self.0);
        }
    }
}

fn icon(s: Shape, size: usize, ink: [u8; 3]) -> Option<Icon> {
    let cov = coverage(s, size);
    unsafe {
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size as i32,
                // negative: top row first
                biHeight: -(size as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let color = CreateDIBSection(None, &bi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        if bits.is_null() {
            let _ = DeleteObject(HGDIOBJ(color.0));
            return None;
        }
        let px = std::slice::from_raw_parts_mut(bits as *mut u8, size * size * 4);
        for (p, a) in px.as_chunks_mut::<4>().0.iter_mut().zip(&cov) {
            // premultiplied, blue first
            let m = |c: u8| (c as u32 * *a as u32 / 255) as u8;
            p.copy_from_slice(&[m(ink[2]), m(ink[1]), m(ink[0]), *a]);
        }
        // (the mask is not looked at for a picture with transparency, but there must be one)
        let mask_bits = vec![0u8; size.div_ceil(16) * 2 * size];
        let mask = CreateBitmap(size as i32, size as i32, 1, 1, Some(mask_bits.as_ptr() as _));
        let info = ICONINFO { fIcon: true.into(), xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let made = CreateIconIndirect(&info);
        let _ = DeleteObject(HGDIOBJ(color.0));
        let _ = DeleteObject(HGDIOBJ(mask.0));
        made.ok().map(Icon)
    }
}

/// The taskbar is light (Windows' own setting, apart from the apps' one).
fn light_taskbar() -> bool {
    let (mut data, mut size) = (0u32, 4u32);
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    read.is_ok() && data == 1
}

pub struct Thumb {
    list: ITaskbarList3,
    hwnd: HWND,
    /// previous, play, pause, next, mini
    icons: Vec<Icon>,
    look: (usize, bool),
    added: bool,
    shown: Option<(bool, bool)>,
    retry: Instant,
}

impl Thumb {
    pub fn new(win: &Window) -> Option<Thumb> {
        let list: ITaskbarList3 = unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER) }.ok()?;
        unsafe { list.HrInit() }.ok()?;
        let mut t = Thumb { list, hwnd: win.hwnd, icons: Vec::new(), look: (0, false), added: false, shown: None, retry: Instant::now() };
        t.draw();
        (t.icons.len() == ICONS.len()).then_some(t)
    }

    /// The pictures for this screen and this taskbar. True when they changed.
    fn draw(&mut self) -> bool {
        let dpi = unsafe { GetDpiForWindow(self.hwnd) }.max(96);
        let size = (unsafe { GetSystemMetricsForDpi(SM_CXSMICON, dpi) }.clamp(16, 64)) as usize;
        let light = light_taskbar();
        if self.look == (size, light) && self.icons.len() == ICONS.len() {
            return false;
        }
        let ink = if light { [0x1c, 0x1c, 0x1e] } else { [0xff, 0xff, 0xff] };
        let icons: Vec<Icon> = ICONS.into_iter().filter_map(|s| icon(s, size, ink)).collect();
        if icons.len() != ICONS.len() {
            return false;
        }
        self.icons = icons;
        self.look = (size, light);
        true
    }

    /// The taskbar made the window's button again: it has none of ours anymore.
    pub fn created(&mut self) {
        self.added = false;
        self.shown = None;
        self.retry = Instant::now();
    }

    /// Windows' colors or the screen changed: the pictures follow.
    pub fn look_changed(&mut self) {
        if self.draw() {
            self.shown = None;
        }
    }

    fn buttons(&self, playing: bool, any: bool) -> [THUMBBUTTON; 4] {
        let make = |id: u32, icon: &Icon, tip: &str, on: bool| {
            let mut b = THUMBBUTTON {
                dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
                iId: id,
                hIcon: icon.0,
                dwFlags: if on { THBF_ENABLED } else { THBF_DISABLED },
                ..Default::default()
            };
            for (d, c) in b.szTip.iter_mut().zip(tip.encode_utf16().take(259)) {
                *d = c;
            }
            b
        };
        [
            make(PREV, &self.icons[0], tr("Previous"), any),
            make(PLAY, &self.icons[if playing { 2 } else { 1 }], if playing { tr("Pause") } else { tr("Play") }, true),
            make(NEXT, &self.icons[3], tr("Next"), any),
            make(MINI, &self.icons[4], tr("Mini player"), true),
        ]
    }

    /// Every tick: the buttons say what a click would do now. `any`: there is a song to go from.
    pub fn update(&mut self, playing: bool, any: bool) {
        if self.shown == Some((playing, any)) || Instant::now() < self.retry {
            return;
        }
        let b = self.buttons(playing, any);
        let done = unsafe { if self.added { self.list.ThumbBarUpdateButtons(self.hwnd, &b) } else { self.list.ThumbBarAddButtons(self.hwnd, &b) } };
        match done {
            Ok(()) => {
                self.added = true;
                self.shown = Some((playing, any));
            }
            // no button in the taskbar yet (the window is not shown), or Explorer is restarting
            Err(_) => self.retry = Instant::now() + Duration::from_secs(2),
        }
    }

    /// For the tests: the five pictures side by side as Windows draws them, on the taskbar's color (width, height,
    /// then blue, green, red, alpha per pixel).
    #[cfg(feature = "test-hook")]
    pub fn picture(&self) -> Option<(usize, usize, Vec<u8>)> {
        use windows::Win32::{
            Graphics::Gdi::{CreateCompatibleDC, DeleteDC, SelectObject},
            UI::WindowsAndMessaging::{DI_NORMAL, DrawIconEx},
        };
        let (size, light) = self.look;
        let (w, h) = (size * 5 + 48, size + 16);
        unsafe {
            let bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(None, &bi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            let px = std::slice::from_raw_parts_mut(bits as *mut u8, w * h * 4);
            let back = if light { 0xf0u8 } else { 0x24 };
            px.fill(back);
            let dc = CreateCompatibleDC(None);
            let old = SelectObject(dc, HGDIOBJ(bmp.0));
            for (i, icon) in self.icons.iter().enumerate() {
                let _ = DrawIconEx(dc, 8 + (i * (size + 8)) as i32, 8, icon.0, size as i32, size as i32, 0, None, DI_NORMAL);
            }
            let out = px.to_vec();
            SelectObject(dc, old);
            let _ = DeleteDC(dc);
            let _ = DeleteObject(HGDIOBJ(bmp.0));
            Some((w, h, out))
        }
    }

    #[cfg(feature = "test-hook")]
    pub fn state(&self) -> serde_json::Value {
        serde_json::json!({ "added": self.added, "playing": self.shown.map(|s| s.0), "any": self.shown.map(|s| s.1), "size": self.look.0, "light": self.look.1 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes() {
        for size in [16usize, 20, 24, 32] {
            for s in ICONS {
                let c = coverage(s, size);
                let ink: u32 = c.iter().map(|v| *v as u32).sum::<u32>() / 255;
                let area = (size * size) as u32;
                assert!(ink > area / 8 && ink < area / 2, "a readable glyph with air around it: {ink} of {area}");
                // nothing touches the edge of the picture
                assert!((0..size).all(|i| c[i] == 0 && c[(size - 1) * size + i] == 0 && c[i * size] == 0 && c[i * size + size - 1] == 0));
            }
            // previous is next seen in a mirror
            let (p, n) = (coverage(Shape::Prev, size), coverage(Shape::Next, size));
            let off: u32 = (0..size * size).map(|i| (p[i] as i32 - n[i / size * size + (size - 1 - i % size)] as i32).unsigned_abs()).sum();
            assert!(off < (size * size * 6) as u32, "{off}");
        }
    }

    #[test]
    fn clicks() {
        let wp = |id: u32, code: u32| WPARAM(((code << 16) | id) as usize);
        assert_eq!(clicked(WM_COMMAND, wp(PLAY, THBN_CLICKED)), Some(PLAY));
        assert_eq!(clicked(WM_COMMAND, wp(NEXT, THBN_CLICKED)), Some(NEXT));
        assert_eq!(clicked(WM_COMMAND, wp(MINI, THBN_CLICKED)), Some(MINI));
        // the search field's own notifications, and other ids, are not ours
        assert_eq!(clicked(WM_COMMAND, wp(PLAY, 0x0300)), None);
        assert_eq!(clicked(WM_COMMAND, wp(7, THBN_CLICKED)), None);
        assert_eq!(clicked(WM_COMMAND + 1, wp(PLAY, THBN_CLICKED)), None);
    }

    #[test]
    fn icons_are_made() {
        for s in ICONS {
            assert!(icon(s, 20, [255, 255, 255]).is_some());
        }
    }
}
