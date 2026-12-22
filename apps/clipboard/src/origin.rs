//! Where a copy comes from, as people know it: "Microsoft Edge" and its icon rather than "msedge". The history keeps
//! the program's file name; its real name (the one written in the program) and its icon are read on a thread, once, and
//! until then a plain name is shown.

use crate::image::{self, Bgra};
use std::path::{Path, PathBuf};
use windows::{
    Win32::{
        Foundation::SIZE,
        Graphics::Gdi::{BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, GetObjectW, HGDIOBJ, ReleaseDC},
        System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW},
        UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY},
    },
    core::{HSTRING, PCWSTR},
};

#[derive(Clone, Debug, Default)]
pub struct Origin {
    pub name: String,
    /// Its icon, a PNG.
    pub icon: Option<std::rc::Rc<Vec<u8>>>,
}

/// The icon's side, in pixels (shown at 16, whatever the screen's scale).
const ICON: i32 = 32;

/// Programs whose file name says little, for when the program itself cannot be read.
const KNOWN: &[(&str, &str)] = &[
    ("applicationframehost", "Windows"),
    ("chrome", "Google Chrome"),
    ("cmd", "Command Prompt"),
    ("code", "Visual Studio Code"),
    ("excel", "Excel"),
    ("explorer", "Windows Explorer"),
    ("ms-teams", "Microsoft Teams"),
    ("msedge", "Microsoft Edge"),
    ("mspaint", "Paint"),
    ("olk", "Outlook"),
    ("onenote", "OneNote"),
    ("outlook", "Outlook"),
    ("plume", "Plume Web"),
    ("plume-fex", "Plume FEx"),
    ("plume-pdf", "Plume PDF"),
    ("powerpnt", "PowerPoint"),
    ("screenclippinghost", "Snipping Tool"),
    ("snippingtool", "Snipping Tool"),
    ("windowsterminal", "Terminal"),
    ("winword", "Word"),
];

/// A name from the file name alone: "msedge.exe" → "Microsoft Edge", "my-tool.exe" → "My tool".
pub fn plain_name(exe: &str) -> String {
    let stem = exe.trim();
    let stem = if stem.to_lowercase().ends_with(".exe") { &stem[..stem.len() - 4] } else { stem };
    let low = stem.to_lowercase();
    if let Some((_, name)) = KNOWN.iter().find(|k| k.0 == low) {
        return (*name).to_string();
    }
    let capital = |s: &str| {
        let mut c = s.chars();
        c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
    };
    if let Some(rest) = low.strip_prefix("plume-") {
        return format!("Plume {}", capital(rest));
    }
    capital(&stem.replace(['-', '_'], " "))
}

/// The name written in a program is shown when it is one: not empty, not a sentence, not a file name.
fn sane(name: &str) -> bool {
    let n = name.trim();
    !n.is_empty() && n.chars().count() <= 40 && !n.to_lowercase().ends_with(".exe") && !n.contains(['\\', '/', '\n'])
}

/// Its name and icon, read from the program (on a worker thread). `path`: where it was when something was copied from
/// it, if known.
pub fn read(exe: &str, path: Option<PathBuf>) -> (String, Option<Vec<u8>>) {
    let plain = plain_name(exe);
    let Some(path) = path.filter(|p| p.is_file()).or_else(|| find(exe)) else { return (plain, None) };
    // (Plume's browser: its file says "Plume")
    let known = exe.eq_ignore_ascii_case("plume.exe");
    let name = if known { None } else { plume_ui::program::description(&path) }.filter(|n| sane(n)).map_or(plain, |n| n.trim().to_string());
    (name, icon(&path).and_then(|b| image::encode_png(&b)))
}

/// Where Windows says a program is (App Paths), else in its own folders.
fn find(exe: &str) -> Option<PathBuf> {
    if exe.is_empty() || exe.contains(['\\', '/', ':']) {
        return None;
    }
    let key = HSTRING::from(format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{exe}"));
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let mut buf = [0u16; 1024];
        let mut size = size_of_val(&buf) as u32;
        let ok = unsafe { RegGetValueW(root, &key, PCWSTR::null(), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as _), Some(&mut size)) }.is_ok();
        if ok {
            let n = (size as usize / 2).saturating_sub(1).min(buf.len());
            let p = PathBuf::from(String::from_utf16_lossy(&buf[..n]).trim_matches('"'));
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let win = PathBuf::from(std::env::var_os("WINDIR")?);
    [win.join("System32").join(exe), win.join(exe)].into_iter().find(|p| p.is_file())
}

/// The icon Windows shows for a program.
fn icon(path: &Path) -> Option<Bgra> {
    unsafe {
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None).ok()?;
        let bmp = factory.GetImage(SIZE { cx: ICON, cy: ICON }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK).ok()?;
        let mut info = BITMAP::default();
        GetObjectW(HGDIOBJ(bmp.0), size_of::<BITMAP>() as i32, Some(&mut info as *mut BITMAP as _));
        let (w, h) = (info.bmWidth, info.bmHeight.abs());
        let mut out = None;
        if (1..=512).contains(&w) && (1..=512).contains(&h) {
            let mut bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    // (negative: the top row first)
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut px = vec![0u8; (w * h * 4) as usize];
            let dc = GetDC(None);
            let lines = GetDIBits(dc, bmp, 0, h as u32, Some(px.as_mut_ptr() as _), &mut bi, DIB_RGB_COLORS);
            ReleaseDC(None, dc);
            if lines == h {
                let mut b = Bgra { w: w as u32, h: h as u32, px };
                straight(&mut b);
                out = Some(b);
            }
        }
        let _ = DeleteObject(HGDIOBJ(bmp.0));
        out
    }
}

/// The shell gives colours already multiplied by their transparency: divided again, as a PNG wants them. An icon
/// without any transparency is opaque.
fn straight(b: &mut Bgra) {
    let none = b.px.as_chunks::<4>().0.iter().all(|p| p[3] == 0);
    for p in b.px.as_chunks_mut::<4>().0 {
        if none {
            p[3] = 255;
        } else if p[3] != 0 {
            for k in 0..3 {
                p[k] = (p[k] as u32 * 255 / p[3] as u32).min(255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_file_names() {
        for (exe, name) in [
            ("msedge.exe", "Microsoft Edge"),
            ("SnippingTool.exe", "Snipping Tool"),
            ("Code.exe", "Visual Studio Code"),
            ("plume.exe", "Plume Web"),
            ("plume-notepad.exe", "Plume Notepad"),
            ("my-tool.exe", "My tool"),
            ("élan.EXE", "Élan"),
            ("", ""),
        ] {
            assert_eq!(plain_name(exe), name, "{exe}");
        }
        assert!(sane("Notepad") && !sane("") && !sane("tool.exe") && !sane(&"long ".repeat(20)));
    }

    /// A program of Windows has a name and an icon; one that is nowhere keeps the name made from its file.
    #[test]
    fn read_from_the_program() {
        image::init_thread();
        let (name, icon) = read("notepad.exe", None);
        assert!(!name.is_empty() && !name.contains(".exe"), "{name}");
        assert!(icon.is_some_and(|p| p.starts_with(b"\x89PNG")));
        let (name, icon) = read("plume-nothing-here-1234.exe", Some(PathBuf::from(r"C:\nowhere\x.exe")));
        assert_eq!((name.as_str(), icon), ("Plume Nothing-here-1234", None));
    }
}
