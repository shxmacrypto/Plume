//! What is done with clips outside of Plume Replay: copied as files, dragged into another app, shown in their folder,
//! opened in Plume Cut. Nothing is sent anywhere.
//!
//! Test builds with PLUME_REPLAY_CLIPBOARD=off do none of it, and remember what was asked (`copied`, `asked`).

use crate::{
    draw,
    i18n::{fill, tr},
    library::Clip,
    msg::Msg,
    pix::{self, Pix},
    sys,
    ui::{Core, with_app},
    video,
};
use plume_ui::{Color, Cx, Gfx, Rect, Theme, parts::ink_on, rect};
use std::{
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::{Path, PathBuf},
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::{COLORREF, ERROR_CANCELLED, ERROR_SHARING_VIOLATION, GlobalFree, HANDLE, HWND, POINT, SIZE},
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::{BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS, DeleteObject, HBITMAP},
            Imaging::*,
        },
        Storage::FileSystem::{DELETE, FILE_FLAG_OPEN_NO_RECALL},
        System::{
            Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize, IDataObject},
            DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData},
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
            Ole::{CF_DIB, CF_HDROP, DROPEFFECT_COPY, IDropSource},
        },
        UI::{
            HiDpi::GetDpiForWindow,
            Shell::{
                CFSTR_PREFERREDDROPEFFECT, CLSID_DragDropHelper, Common::ITEMIDLIST, DSH_ALLOWDROPDESCRIPTIONTEXT, IDragSourceHelper2, ILCreateFromPathW,
                ILFree, IShellItemImageFactory, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHCreateDataObject, SHCreateItemFromParsingName, SHDRAGIMAGE,
                SHDoDragDrop, SHELLEXECUTEINFOW, SHOpenFolderAndSelectItems, SIIGBF_INCACHEONLY, SIIGBF_THUMBNAILONLY, ShellExecuteExW,
            },
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{HSTRING, PCWSTR, w},
};
use windows_numerics::Vector2;

// ---- the tests ----

#[cfg(any(test, feature = "test-hook"))]
thread_local! {
    static COPIED: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(vec![]) };
    static ASKED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(vec![]) };
}

/// True: this is a test, nothing is done, only remembered.
fn pretend(what: &str, files: &[PathBuf]) -> bool {
    #[cfg(any(test, feature = "test-hook"))]
    if cfg!(test) || std::env::var("PLUME_REPLAY_CLIPBOARD").as_deref() == Ok("off") {
        match what {
            "copy" => COPIED.with(|c| *c.borrow_mut() = files.to_vec()),
            _ => ASKED.with(|a| a.borrow_mut().extend(files.iter().map(|f| format!("{what} {}", f.display())))),
        }
        return true;
    }
    let _ = (what, files);
    false
}

/// The files the clipboard would hold.
#[cfg(feature = "test-hook")]
pub fn copied() -> Vec<PathBuf> {
    COPIED.with(|c| c.borrow().clone())
}

/// What was asked of other programs: "drag C:\…", "show …", "open …", "cut …".
#[cfg(feature = "test-hook")]
pub fn asked() -> Vec<String> {
    ASKED.with(|a| a.borrow().clone())
}

// ---- the clipboard ----

/// Copies files as Explorer does (Ctrl+V pastes them in Discord, in a folder…). False: another program holds the
/// clipboard.
pub fn copy_files(core: &Core, files: &[PathBuf]) -> bool {
    // (pasted in a folder, it is a copy: the clip stays where it is)
    let effect = || (unsafe { RegisterClipboardFormatW(CFSTR_PREFERREDDROPEFFECT) }, DROPEFFECT_COPY.0.to_le_bytes().to_vec());
    !files.is_empty() && (pretend("copy", files) || put(core.win.hwnd, &[(CF_HDROP.0 as u32, drop_list(files)), effect()]))
}

/// The list of files as Explorer writes it: a header (DROPFILES), then the paths.
fn drop_list(files: &[PathBuf]) -> Vec<u8> {
    let mut b = vec![];
    b.extend(20u32.to_le_bytes()); // where the paths start
    b.extend([0; 12]); // the place of a drop: none
    b.extend(1u32.to_le_bytes()); // the paths are in UTF-16
    for f in files {
        b.extend(f.as_os_str().encode_wide().chain(Some(0)).flat_map(u16::to_le_bytes));
    }
    b.extend([0; 2]);
    b
}

/// Everything is given at once: what is copied can still be pasted when Plume Replay is closed. True: the first of these forms
/// is there.
fn put(hwnd: HWND, forms: &[(u32, Vec<u8>)]) -> bool {
    unsafe {
        // (other programs often read the clipboard for a moment just after a change)
        let mut tries = 0;
        while OpenClipboard(Some(hwnd)).is_err() {
            tries += 1;
            if tries > 15 {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let ok = EmptyClipboard().is_ok()
            && forms.split_first().is_some_and(|(first, rest)| {
                let ok = give(first.0, &first.1);
                for (kind, data) in rest.iter().filter(|_| ok) {
                    give(*kind, data);
                }
                ok
            });
        let _ = CloseClipboard();
        ok
    }
}

/// Gives a block of memory to the clipboard, which is open.
fn give(format: u32, data: &[u8]) -> bool {
    unsafe {
        let Ok(mem) = GlobalAlloc(GMEM_MOVEABLE, data.len()) else { return false };
        let p = GlobalLock(mem) as *mut u8;
        if !p.is_null() {
            // SAFETY: a block of this size, held until GlobalUnlock
            std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
            let _ = GlobalUnlock(mem);
            // (from then on the memory is the clipboard's, unless it refused it)
            if SetClipboardData(format, Some(HANDLE(mem.0))).is_ok() {
                return true;
            }
        }
        let _ = GlobalFree(Some(mem));
        false
    }
}

/// Copies clips, and says so.
pub fn copy(core: &mut Core, ids: &[u64]) {
    let files = there(core, ids);
    if files.is_empty() {
        return missing(core, ids.len());
    }
    if !copy_files(core, &files) {
        return core.complain(tr("Another program holds the clipboard: try again."));
    }
    let n = files.len();
    if n < ids.len() {
        core.library.look();
        return core.complain(match n {
            1 => tr("Only one clip is copied: the rest is no longer there.").into(),
            _ => fill(tr("{} clips copied. The rest is no longer there."), &[&n.to_string()]),
        });
    }
    core.say(match n {
        1 => tr("Copied: paste it where you want.").into(),
        _ => fill(tr("{} clips copied: paste them where you want."), &[&n.to_string()]),
    });
}

/// Copies the picture of a clip that its player shows at `at` ([`video::Player::shown`]), as large as the clip and with nothing
/// over it, and says so.
pub fn picture(core: &mut Core, id: u64, at: i64) {
    let Some(f) = file(core, id) else { return };
    let window = core.win.sender();
    std::thread::spawn(move || {
        sys::gently();
        // (PNG first: it keeps every point, and it is what browsers and chats ask for; the other form is for all the rest)
        let forms = video::still(&f, at).and_then(|p| {
            let png = pix::encode(&p, None)?;
            Some([(unsafe { RegisterClipboardFormatW(w!("PNG")) }, png), (CF_DIB.0 as u32, dib(&p))])
        });
        window.send(move |h, cx| {
            let Some(a) = with_app(h) else { return };
            match forms {
                None => a.core.complain(tr("This clip cannot be read.")),
                Some(forms) if pretend_picture(&a.core, &forms[0].1) || put(a.core.win.hwnd, &forms) => a.core.say(tr("Copied: paste it where you want.")),
                Some(_) => a.core.complain(tr("Another program holds the clipboard: try again.")),
            }
            a.hear(Msg::Wake, cx);
        });
    });
}

/// Tests: the picture is a file of the app's folder, not in the clipboard.
fn pretend_picture(core: &Core, png: &[u8]) -> bool {
    let f = core.dir.join("copied.png");
    pretend("picture", std::slice::from_ref(&f)) && std::fs::write(f, png).is_ok()
}

/// A picture as every program of Windows takes it (CF_DIB): three bytes a point, the last row first.
fn dib(p: &Pix) -> Vec<u8> {
    let row = (p.w as usize * 3).next_multiple_of(4);
    let size = row * p.h as usize;
    let mut b = Vec::with_capacity(40 + size);
    for v in [40, p.w, p.h, 1 | 24 << 16, BI_RGB.0, size as u32, 0, 0, 0, 0] {
        b.extend(v.to_le_bytes());
    }
    for l in p.px.chunks_exact((p.w as usize * 4).max(4)).rev() {
        b.extend(l.as_chunks::<4>().0.iter().flat_map(|q| [q[0], q[1], q[2]]));
        b.resize(b.len().next_multiple_of(4), 0);
    }
    b
}

/// The files of these clips, in the order of the list, without those that are gone.
fn there(core: &Core, ids: &[u64]) -> Vec<PathBuf> {
    core.library.clips().iter().filter(|c| ids.contains(&c.id) && core.library.there(c)).map(|c| c.path.clone()).collect()
}

/// Says that these clips are gone; the list is read again.
fn missing(core: &mut Core, n: usize) {
    if n == 0 {
        return;
    }
    core.library.look();
    core.complain(match n {
        _ if core.library.lost() => tr("The folder of the clips cannot be reached."),
        1 => tr("This clip is no longer there."),
        _ => tr("These clips are no longer there."),
    });
}

// ---- the Recycle Bin ----

/// Why a clip did not go to the Recycle Bin.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Why {
    Open,
    NoBin,
    Lost,
}

/// To the Recycle Bin, and says so.
pub fn bin(core: &mut Core, ids: &[u64]) {
    let clips: Vec<Clip> = core.library.clips().iter().filter(|c| ids.contains(&c.id)).cloned().collect();
    let here: Vec<u64> = clips.iter().filter(|c| core.library.there(c)).map(|c| c.id).collect();
    let stayed = core.library.bin(ids);
    for c in clips.iter().filter(|c| !stayed.contains(&c.id)) {
        core.thumbs.forget(&c.path);
        if core.live.last == Some(c.id) {
            core.live.last = None;
        }
    }
    let why = match clips.iter().find(|c| stayed.contains(&c.id)) {
        Some(c) if !core.library.there(c) => Why::Lost,
        Some(c) if held(&c.path) => Why::Open,
        _ => Why::NoBin,
    };
    let went = here.iter().filter(|id| !stayed.contains(id)).count();
    match (went, stayed.len()) {
        (0, 0) => missing(core, clips.len()),
        (n, 0) => core.say(binned(n, 0, why)),
        (n, s) => core.complain(binned(n, s, why)),
    }
}

/// The part just written (`new`) takes the place of its clip, which goes to the Recycle Bin. None: it could not, `new` is
/// one more clip, and that was said.
pub fn trim(core: &mut Core, id: u64, new: &Path) -> Option<u64> {
    if let Some(c) = core.library.get(id).filter(|c| core.library.there(c)).cloned() {
        // (while they can be told from the file)
        core.thumbs.forget(&c.path);
    }
    let r = core.library.replace(id, new);
    match r {
        Ok(_) => core.say(tr("Trimmed. The whole clip is in the Recycle Bin.")),
        Err(Some(_)) => core.complain(tr("The clip could not be replaced: the part is saved as a new clip.")),
        Err(None) => core.complain(tr("The new clip cannot be read.")),
    }
    r.ok()
}

fn binned(went: usize, stayed: usize, why: Why) -> String {
    match (went, stayed) {
        (1, 0) => tr("In the Recycle Bin.").into(),
        (n, 0) => fill(tr("{} clips are in the Recycle Bin."), &[&n.to_string()]),
        (0, _) if why == Why::Lost => tr("The folder of the clips cannot be reached.").into(),
        (0, 1) if why == Why::Open => tr("This clip is open in another program: it was not deleted.").into(),
        (0, 1) => tr("The Recycle Bin cannot take this clip: it was not deleted.").into(),
        (0, _) => tr("These clips were not deleted: they are open in another program, or the Recycle Bin cannot take them.").into(),
        (n, s) => {
            let words = tr("In the Recycle Bin: {}. Not deleted: {}, open in another program or refused by the Recycle Bin.");
            fill(words, &[&n.to_string(), &s.to_string()])
        }
    }
}

/// Another program has this file open, and does not let it be deleted. (Its content is not asked for: a file that is only
/// in the cloud is not downloaded.)
fn held(p: &Path) -> bool {
    let r = std::fs::OpenOptions::new().access_mode(DELETE.0).custom_flags(FILE_FLAG_OPEN_NO_RECALL.0).open(p);
    r.is_err_and(|e| e.raw_os_error() == Some(ERROR_SHARING_VIOLATION.0 as i32))
}

// ---- other programs ----

/// Asks Windows something that can take a moment, on a thread of its own (Windows handles messages meanwhile: never in
/// an event of the window). When it cannot, `failed` is said.
fn away(core: &Core, failed: &'static str, ask: impl FnOnce() -> bool + Send + 'static) {
    let window = core.win.sender();
    std::thread::spawn(move || {
        let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
        if !ask() {
            window.send(move |h, cx| {
                if let Some(a) = with_app(h) {
                    a.core.complain(failed);
                    a.aloud();
                    a.hear(Msg::Wake, cx);
                }
            });
        }
        if com {
            unsafe { CoUninitialize() };
        }
    });
}

/// The file of a clip; when it is gone, that is said.
pub fn file(core: &mut Core, id: u64) -> Option<PathBuf> {
    let f = there(core, &[id]).pop();
    if f.is_none() {
        missing(core, 1);
    }
    f
}

/// Shows a clip in its folder.
pub fn reveal(core: &mut Core, id: u64) {
    let Some(f) = file(core, id) else { return };
    if pretend("show", std::slice::from_ref(&f)) {
        return;
    }
    away(core, tr("The folder of the clip cannot be opened."), move || {
        // (Plume FEx, when it is the one that opens folders)
        if plume_ui::folder::fex().is_some() {
            plume_ui::folder::show(&f);
            return true;
        }
        unsafe {
            let item = ILCreateFromPathW(&HSTRING::from(f.as_path()));
            if item.is_null() {
                return false;
            }
            let ok = SHOpenFolderAndSelectItems(item, None, 0).is_ok();
            ILFree(Some(item));
            ok
        }
    });
}

/// Opens the folder of the clips, made first when it is not there yet. The disk it is on may no longer answer: the window
/// does not wait for it.
pub fn open_folder(core: &Core) {
    let d = core.set.save_dir();
    let test = pretend("folder", std::slice::from_ref(&d));
    away(core, tr("The folder of the clips cannot be opened."), move || {
        // (tests: a disk that takes its time)
        #[cfg(feature = "test-hook")]
        if let Some(s) = std::env::var("PLUME_REPLAY_SLOW").ok().and_then(|s| s.parse().ok()) {
            std::thread::sleep(Duration::from_secs(s));
        }
        let _ = std::fs::create_dir_all(&d);
        if test {
            return d.is_dir();
        }
        let d = HSTRING::from(d.as_path());
        let mut i = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            // (this thread ends right after; what goes wrong is said by the app)
            fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpVerb: w!("open"),
            lpFile: PCWSTR(d.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        unsafe { ShellExecuteExW(&mut i) }.is_ok()
    });
}

/// Opens a clip with the program Windows uses for videos.
pub fn open_outside(core: &mut Core, id: u64) {
    let Some(f) = file(core, id) else { return };
    if pretend("open", std::slice::from_ref(&f)) {
        return;
    }
    away(core, tr("Windows cannot open this clip."), move || unsafe {
        let f = HSTRING::from(f.as_path());
        let mut i = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            // (this thread ends right after)
            fMask: SEE_MASK_NOASYNC,
            lpFile: PCWSTR(f.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        // (closing Windows' list of programs is an answer, not a failure)
        ShellExecuteExW(&mut i).map_or_else(|e| e.code() == ERROR_CANCELLED.to_hresult(), |_| true)
    });
}

/// Plume Cut is installed.
pub fn cut_is_there() -> bool {
    sys::sibling("plume-cut.exe").is_some()
}

pub fn open_in_cut(core: &mut Core, id: u64) {
    let Some(f) = file(core, id) else { return };
    let Some(cut) = sys::sibling("plume-cut.exe") else { return core.complain(tr("Plume Cut is not installed.")) };
    if pretend("cut", std::slice::from_ref(&f)) {
        return;
    }
    away(core, tr("Plume Cut did not start."), move || sys::open_in(&cut, &f));
}

// ---- dragging ----

/// Drags clips out of the window, once the event is over.
pub fn drag(core: &Core, ids: &[u64], cx: &mut Cx) {
    let files = there(core, ids);
    if files.is_empty() {
        let n = ids.len();
        return cx.after(move |w| {
            w.with(|h, cx| {
                if let Some(a) = with_app(h) {
                    missing(&mut a.core, n);
                    a.hear(Msg::Wake, cx);
                }
            });
        });
    }
    if pretend("drag", &files) {
        return;
    }
    let (gfx, theme) = (core.gfx.clone(), core.theme.clone());
    // (the pointer is Windows' until the drop)
    cx.capture(false);
    cx.after(move |w| unsafe {
        let Some(data) = data_of(&files) else { return };
        ghost(&data, &gfx, &theme, &files, GetDpiForWindow(w.hwnd).max(96) as f32 / 96.0);
        // a copy only: wherever it is dropped, the clip stays in its folder
        let _ = SHDoDragDrop(Some(w.hwnd), &data, None::<&IDropSource>, DROPEFFECT_COPY);
    });
}

/// These files as Windows hands them from one program to another. They may come from several folders.
fn data_of(files: &[PathBuf]) -> Option<IDataObject> {
    unsafe {
        let items: Vec<*const ITEMIDLIST> =
            files.iter().map(|f| ILCreateFromPathW(&HSTRING::from(f.as_path())).cast_const()).filter(|i| !i.is_null()).collect();
        // (told as things of the desktop, the root of all folders: their folders need not be the same)
        let desktop = ITEMIDLIST::default();
        let data = if items.is_empty() { None } else { SHCreateDataObject(Some(&desktop), Some(&items), None::<&IDataObject>).ok() };
        items.iter().for_each(|i| ILFree(Some(*i)));
        data
    }
}

/// The small picture under the pointer while files are dragged.
fn ghost(data: &IDataObject, gfx: &Gfx, theme: &Theme, files: &[PathBuf], scale: f32) -> Option<()> {
    unsafe {
        let helper: IDragSourceHelper2 = CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok()?;
        // ("Copy to…" is written beside it by the folder under the pointer)
        let _ = helper.SetFlags(DSH_ALLOWDROPDESCRIPTIONTEXT.0 as u32);
        let (w, h, px) = card(gfx, theme, files, scale)?;
        let bmp = bitmap(w, h, &px)?;
        let i = SHDRAGIMAGE {
            sizeDragImage: SIZE { cx: w as i32, cy: h as i32 },
            ptOffset: POINT { x: (CARD.w / 2.0 * scale) as i32, y: ((CARD.y + CARD.h * 0.7) * scale) as i32 },
            hbmpDragImage: bmp,
            crColorKey: COLORREF(0xffffffff),
        };
        // (the bitmap is the helper's from now on, unless it refused it)
        if helper.InitializeFromBitmap(&i, data).is_err() {
            let _ = DeleteObject(bmp.into());
            return None;
        }
        Some(())
    }
}

const CARD: Rect = Rect { x: 1.0, y: 9.0, w: 144.0, h: 81.0 };

/// Draws it: the clip's picture when Windows has one ready, else a quiet card with a play sign; a second card behind
/// and their number when there are several. Its size and its pixels, premultiplied.
fn card(gfx: &Gfx, t: &Theme, files: &[PathBuf], scale: f32) -> Option<(u32, u32, Vec<u8>)> {
    unsafe {
        let (w, h) = ((156.0 * scale).ceil() as u32, (92.0 * scale).ceil() as u32);
        let page = gfx.wic.CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad).ok()?;
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0 * scale,
            dpiY: 96.0 * scale,
            ..Default::default()
        };
        let rt = gfx.d2d.CreateWicBitmapRenderTarget(&page, &props).ok()?;
        let brush = |c: Color| rt.CreateSolidColorBrush(&draw::col(c), None).ok();
        let shape = |r: Rect| D2D1_ROUNDED_RECT { rect: draw::rf(r), radiusX: 10.0, radiusY: 10.0 };
        let layer = |r: Rect, c: Color| {
            if let (Some(b), Some(edge)) = (brush(c), brush(Color::hexa(if t.dark { 0xffffff } else { 0x000000 }, 0.18))) {
                rt.FillRoundedRectangle(&shape(r), &b);
                rt.DrawRoundedRectangle(&shape(r), &edge, 1.0, None);
            }
        };
        rt.BeginDraw();
        rt.Clear(None);
        if files.len() > 1 {
            layer(rect(CARD.x + 9.0, CARD.y - 8.0, CARD.w, CARD.h), t.solid2);
        }
        layer(CARD, t.solid);
        if let Some(b) = files.first().and_then(|f| ready_picture(gfx, f, (CARD.w * scale) as i32)).and_then(|p| rt.CreateBitmapFromWicBitmap(&p, None).ok()) {
            draw::cover(&rt, &b, CARD, 10.0, 1.0);
        }
        let (cx, cy) = (CARD.x + CARD.w / 2.0, CARD.y + CARD.h / 2.0);
        let round = |x, y, r| D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: r, radiusY: r };
        if let (Some(shade), Some(white)) = (brush(Color::hexa(0x000000, 0.45)), brush(Color::hex(0xffffff))) {
            rt.FillEllipse(&round(cx, cy, 17.0), &shade);
            let path = gfx.d2d.CreatePathGeometry().ok()?;
            let s = path.Open().ok()?;
            s.BeginFigure(Vector2 { X: cx - 5.0, Y: cy - 7.5 }, D2D1_FIGURE_BEGIN_FILLED);
            s.AddLine(Vector2 { X: cx + 8.0, Y: cy });
            s.AddLine(Vector2 { X: cx - 5.0, Y: cy + 7.5 });
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
            s.Close().ok()?;
            rt.FillGeometry(&path, &white, None);
        }
        if files.len() > 1
            && let (Some(under), Some(ink)) = (brush(t.accent), brush(ink_on(t.accent)))
        {
            let n: Vec<u16> = files.len().to_string().encode_utf16().collect();
            let wide = 14.0 + 8.0 * n.len() as f32;
            let r = rect(CARD.x + CARD.w - wide - 6.0, CARD.y + 6.0, wide, 22.0);
            rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: draw::rf(r), radiusX: 11.0, radiusY: 11.0 }, &under);
            let family = HSTRING::from(gfx.ui_font);
            let (style, stretch) = (DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL);
            let f = gfx.dw.CreateTextFormat(&family, gfx.ui_fonts.as_ref(), DWRITE_FONT_WEIGHT_SEMI_BOLD, style, stretch, 13.0, w!("en-us")).ok()?;
            let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            rt.DrawText(&n, &f, &draw::rf(r), &ink, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        }
        rt.EndDraw(None, None).ok()?;
        let mut px = vec![0u8; (w * h * 4) as usize];
        page.CopyPixels(std::ptr::null(), w * 4, &mut px).ok()?;
        Some((w, h, px))
    }
}

/// The picture Windows keeps of a file, only when it is ready: nothing is decoded (nor downloaded) while the pointer
/// waits.
fn ready_picture(gfx: &Gfx, file: &Path, wide: i32) -> Option<IWICBitmap> {
    unsafe {
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(file), None).ok()?;
        let h = item.GetImage(SIZE { cx: wide, cy: wide }, SIIGBF_THUMBNAILONLY | SIIGBF_INCACHEONLY).ok()?;
        let b = gfx.wic.CreateBitmapFromHBITMAP(h, Default::default(), WICBitmapIgnoreAlpha).ok();
        let _ = DeleteObject(h.into());
        // (Direct2D draws no other kind of pixels)
        let conv = gfx.wic.CreateFormatConverter().ok()?;
        conv.Initialize(&b?, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        gfx.wic.CreateBitmapFromSource(&conv, WICBitmapCacheOnLoad).ok()
    }
}

/// Pixels as a bitmap of Windows.
fn bitmap(w: u32, h: u32, px: &[u8]) -> Option<HBITMAP> {
    let i = BITMAPINFO {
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
    unsafe {
        let mut bits = std::ptr::null_mut();
        let b = CreateDIBSection(None, &i, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        if bits.is_null() || px.len() < (w * h * 4) as usize {
            let _ = DeleteObject(b.into());
            return None;
        }
        // SAFETY: the pixels of the bitmap just made, of this size
        std::ptr::copy_nonoverlapping(px.as_ptr(), bits as *mut u8, (w * h * 4) as usize);
        Some(b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::{
        System::{
            Com::{DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL},
            Ole::ReleaseStgMedium,
        },
        UI::Shell::{DragQueryFileW, HDROP},
    };

    fn read(b: &[u8]) -> Vec<String> {
        let units: Vec<u16> = b[20..].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        assert_eq!(&units[units.len() - 2..], [0, 0], "it ends with an empty name");
        String::from_utf16(&units[..units.len() - 2]).unwrap().split('\0').map(String::from).collect()
    }

    #[test]
    fn the_list_of_files_of_the_clipboard() {
        let long = format!(r"D:\Clips\{}\{}.mp4", "é".repeat(150), "x".repeat(200));
        let names = [r"C:\Vidéos\Été à 2.mp4", r"\\server\share\原神 👑.mp4", &long];
        let files: Vec<PathBuf> = names.iter().map(PathBuf::from).collect();
        let b = drop_list(&files);
        assert_eq!(b[..4], 20u32.to_le_bytes());
        assert_eq!(b[4..16], [0; 12]);
        assert_eq!(b[16..20], 1u32.to_le_bytes());
        assert_eq!(read(&b), names);
        assert_eq!(read(&drop_list(&files[..1])), names[..1]);
    }

    /// Files of several folders can be dragged together, and what is dropped is a list of files that every program
    /// understands. (Nothing is dragged here.)
    #[test]
    fn what_is_dragged() {
        let d = std::env::temp_dir().join(format!("plume-replay-test-drag-{}", std::process::id()));
        let files: Vec<PathBuf> = ["Valorant/Été 1.mp4", "Rocket League/b.mp4", "c.mp4"].iter().map(|f| d.join(f.replace('/', "\\"))).collect();
        for f in &files {
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, "x").unwrap();
        }
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            for files in [&files[..1], &files[..]] {
                let data = data_of(files).unwrap();
                let kind =
                    |cf: u16| FORMATETC { cfFormat: cf, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
                let mut m = data.GetData(&kind(CF_HDROP.0)).unwrap();
                let h = HDROP(m.u.hGlobal.0);
                let names: Vec<PathBuf> = (0..DragQueryFileW(h, u32::MAX, None))
                    .map(|i| {
                        let mut b = [0u16; 1024];
                        let n = DragQueryFileW(h, i, Some(&mut b)) as usize;
                        PathBuf::from(String::from_utf16_lossy(&b[..n]))
                    })
                    .collect();
                ReleaseStgMedium(&mut m);
                assert_eq!(names, files);
                let gfx = Gfx::new().unwrap();
                for scale in [1.0, 2.0] {
                    assert!(ghost(&data, &gfx, &Theme::dark(), files, scale).is_some());
                }
                let picture = RegisterClipboardFormatW(w!("DragImageBits")) as u16;
                assert!(data.QueryGetData(&kind(picture)).is_ok(), "the files carry their small picture");
            }
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_picture_every_program_takes() {
        let mut p = Pix::new(3, 2);
        p.px.iter_mut().enumerate().for_each(|(i, v)| *v = if i % 4 == 3 { 255 } else { i as u8 });
        let b = dib(&p);
        assert_eq!(b.len(), 40 + 2 * 12);
        assert_eq!((&b[..16], &b[20..24]), (&[40, 0, 0, 0, 3, 0, 0, 0, 2, 0, 0, 0, 1, 0, 24, 0][..], &[24, 0, 0, 0][..]));
        assert_eq!(b[40..], [12, 13, 14, 16, 17, 18, 20, 21, 22, 0, 0, 0, 0, 1, 2, 4, 5, 6, 8, 9, 10, 0, 0, 0]);
        // (Windows reads it as the same picture: a bitmap file is this, after 14 bytes)
        pix::init_thread();
        let mut file = b"BM".to_vec();
        for v in [14 + b.len() as u32, 0, 54] {
            file.extend(v.to_le_bytes());
        }
        file.extend(&b);
        assert_eq!(pix::decode(&file).unwrap(), p);
    }

    #[test]
    fn a_file_that_another_program_holds() {
        let f = std::env::temp_dir().join(format!("plume-replay-test-held-{}.mp4", std::process::id()));
        std::fs::write(&f, "x").unwrap();
        assert!(!held(&f));
        // (1: it may be read by others, not deleted; 7: all is allowed, as an indexer does)
        for (share, no) in [(1, true), (7, false)] {
            let _open = std::fs::OpenOptions::new().read(true).share_mode(share).open(&f).unwrap();
            assert_eq!(held(&f), no, "{share}");
        }
        std::fs::remove_file(&f).unwrap();
        assert!(!held(&f));
    }

    #[test]
    fn words_of_the_bin() {
        crate::i18n::set("en");
        assert_eq!(binned(1, 0, Why::NoBin), "In the Recycle Bin.");
        assert_eq!(binned(12, 0, Why::NoBin), "12 clips are in the Recycle Bin.");
        assert_ne!(binned(0, 1, Why::Open), binned(0, 1, Why::NoBin));
        assert!(binned(3, 2, Why::Open).starts_with("In the Recycle Bin: 3. Not deleted: 2"));
    }

    /// `PLUME_REPLAY_PICTURES=<folder> cargo test … -- --ignored the_small_picture`: what is seen under the pointer.
    #[test]
    #[ignore = "pictures to look at"]
    fn the_small_picture() {
        let Some(out) = std::env::var_os("PLUME_REPLAY_PICTURES").map(PathBuf::from) else { return };
        crate::pix::init_thread();
        let gfx = Gfx::new().unwrap();
        for (theme, name) in [(Theme::dark(), "dark"), (Theme::light(), "light")] {
            for n in [1, 12, 2000] {
                for scale in [1.0, 2.0] {
                    let (w, h, px) = card(&gfx, &theme, &vec![PathBuf::from("a.mp4"); n], scale).unwrap();
                    // (over a grey page: the picture has no ground of its own)
                    let px = px.as_chunks::<4>().0.iter().flat_map(|p| {
                        let over = |c: u8| (c as u32 + 128 * (255 - p[3] as u32) / 255).min(255) as u8;
                        [over(p[0]), over(p[1]), over(p[2]), 255]
                    });
                    let png = crate::pix::encode(&crate::pix::Pix { w, h, px: px.collect() }, None).unwrap();
                    std::fs::write(out.join(format!("u3-drag-{name}-{n}-{scale}.png")), png).unwrap();
                }
            }
        }
    }
}
