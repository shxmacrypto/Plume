//! Le champ de saisie : un vrai contrôle EDIT de Windows, sans bordure, posé sur la fenêtre le temps de la saisie
//! (adresse, recherche, renommer). On y gagne tout ce que Windows sait faire : IME, sélection, presse-papiers,
//! annulation, lecteurs d'écran. La fenêtre reçoit `EditChanged`, `EditKey` (Entrée, Échap, Tab, flèches) et `EditBlur`.

use super::geom::{Color, Rect};
use std::cell::Cell;
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{
            BeginPaint, BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateBitmap, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW,
            CreatePatternBrush, CreateSolidBrush, DEFAULT_CHARSET, DeleteDC, DeleteObject, EndPaint, FW_NORMAL, FillRect, GetDC, GetTextMetricsW, HBRUSH, HDC,
            HFONT, InvalidateRect, MapWindowPoints, OUT_DEFAULT_PRECIS, PAINTSTRUCT, ReleaseDC, SRCCOPY, SelectObject, SetBkColor, SetBkMode, SetTextColor,
            TEXTMETRICW, TRANSPARENT,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Input::KeyboardAndMouse::{GetKeyState, SetFocus, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_F2, VK_F4, VK_RETURN, VK_TAB, VK_UP},
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, w},
};

pub(super) const WM_APP_EDIT_KEY: u32 = WM_APP + 2;
pub(super) const WM_APP_EDIT_BLUR: u32 = WM_APP + 3;
const EM_SETSEL: u32 = 0x00B1;
const EM_GETSEL: u32 = 0x00B0;
const EM_REPLACESEL: u32 = 0x00C2;
const EM_SETMARGINS: u32 = 0x00D3;
const EM_SETCUEBANNER: u32 = 0x1501;
const EM_SETPASSWORDCHAR: u32 = 0x00CC;
const ES_AUTOHSCROLL: u32 = 0x0080;
const ES_MULTILINE: u32 = 0x0004;
const ES_AUTOVSCROLL: u32 = 0x0040;
const ES_WANTRETURN: u32 = 0x1000;
const EM_GETRECT: u32 = 0x00B2;
const EM_LINESCROLL: u32 = 0x00B6;
const EM_GETLINECOUNT: u32 = 0x00BA;
const EM_UNDO: u32 = 0x00C7;
const EM_GETFIRSTVISIBLELINE: u32 = 0x00CE;

pub struct EditStyle {
    pub fg: Color,
    /// Couleur opaque du fond sous le texte (celle du champ dessiné par l'application).
    pub bg: Color,
    /// Taille du texte en DIP.
    pub size: f32,
    /// Sélection à l'ouverture, en caractères UTF-16 : (début, fin). `None` : curseur à la fin.
    pub select: Option<(usize, usize)>,
    /// Texte grisé affiché quand le champ est vide.
    pub placeholder: String,
    /// Mot de passe : les caractères sont remplacés par des points.
    pub password: bool,
    /// Plusieurs lignes (le texte d'un message) : le champ remplit sa zone, Entrée passe à la ligne, et c'est
    /// Ctrl+Entrée que la fenêtre reçoit.
    pub multiline: bool,
}

/// Tout est en `Cell` : Windows rappelle la fenêtre pendant qu'on manipule le contrôle (couleurs, notifications).
pub(super) struct Edit {
    pub hwnd: HWND,
    font: Cell<HFONT>,
    font_px: Cell<i32>,
    brush: Cell<HBRUSH>,
    fg: Cell<Color>,
    bg: Cell<Color>,
    family: Vec<u16>,
    line_h: Cell<i32>,
    multiline: bool,
    /// Le thème (sombre ou clair) donné à sa barre de défilement, pour ne le changer que s'il le faut.
    dark: Cell<Option<bool>>,
    /// Le texte est en train d'être posé par le programme : pas d'événement « modifié ».
    pub quiet: Cell<bool>,
    /// Shared glass: the colours really drawn under the field, one per column of pixels (`adopt`), its background
    /// instead of the app's plain colour; empty: the app's colour.
    under: std::cell::RefCell<Vec<u32>>,
}

/// The same colours, to two levels in 255 per channel: reading the picture back gives values that move by a level
/// from one image to the next, and that is not a reason to draw the field again.
fn close(a: &[u32], b: &[u32]) -> bool {
    let near = |x: u32, y: u32| (0..3).all(|k| ((x >> (8 * k)) & 0xff).abs_diff((y >> (8 * k)) & 0xff) <= 2);
    a.len() == b.len() && !a.is_empty() && a.iter().zip(b).all(|(&x, &y)| near(x, y))
}

fn wz(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// The field on shared glass (its background is the glass under it, its letters drawn without a box): it is drawn
/// whole again after anything that changes its text, selection or scroll, so no old letter stays.
const GLASS_PROP: PCWSTR = w!("PlumeGlassEdit");

/// Draws the whole field in one go, for the field on shared glass: its background and its text are drawn in memory,
/// then put on screen together. Windows' own way (erase the background, then draw the text) lets the empty field
/// show for an instant each time, which reads as a flicker when the field is drawn again at every key.
unsafe fn paint_whole(h: HWND) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(h, &mut ps);
        let mut rc = RECT::default();
        let _ = GetClientRect(h, &mut rc);
        let (w, hgt) = (rc.right - rc.left, rc.bottom - rc.top);
        if w > 0 && hgt > 0 {
            let mem = CreateCompatibleDC(Some(dc));
            let bmp = CreateCompatibleBitmap(dc, w, hgt);
            if !mem.is_invalid() && !bmp.is_invalid() {
                let old = SelectObject(mem, bmp.into());
                // the window gives the brush (the glass under the field) and the colours, as for any drawing of it
                let parent = GetParent(h).unwrap_or_default();
                let brush = SendMessageW(parent, WM_CTLCOLOREDIT, Some(WPARAM(mem.0 as usize)), Some(LPARAM(h.0 as isize)));
                if brush.0 != 0 {
                    FillRect(mem, &rc, HBRUSH(brush.0 as *mut _));
                }
                const PRF_CLIENT: isize = 4;
                DefSubclassProc(h, WM_PRINTCLIENT, WPARAM(mem.0 as usize), LPARAM(PRF_CLIENT));
                // (the text cursor is drawn by Windows over the field: it steps aside while the picture is put down)
                let _ = HideCaret(Some(h));
                let _ = BitBlt(dc, 0, 0, w, hgt, Some(mem), 0, 0, SRCCOPY);
                let _ = ShowCaret(Some(h));
                SelectObject(mem, old);
            }
            if !bmp.is_invalid() {
                let _ = DeleteObject(bmp.into());
            }
            if !mem.is_invalid() {
                let _ = DeleteDC(mem);
            }
        }
        let _ = EndPaint(h, &ps);
    }
}

thread_local! {
    /// `fit_scroll_bar` is running: showing or hiding the bar resizes the field, which comes back here.
    static FITTING: Cell<bool> = const { Cell::new(false) };
}

/// The lines of text a multi-line field holds, and how many whole lines its text area shows.
unsafe fn lines_and_room(h: HWND) -> (i32, i32) {
    unsafe {
        let lines = SendMessageW(h, EM_GETLINECOUNT, None, None).0 as i32;
        let mut rc = RECT::default();
        SendMessageW(h, EM_GETRECT, None, Some(LPARAM(&mut rc as *mut RECT as isize)));
        // the height of a line: the field's font (the control's own lines are this tall)
        let font = SendMessageW(h, WM_GETFONT, None, None);
        let dc = GetDC(Some(h));
        let prev = (font.0 != 0).then(|| SelectObject(dc, HFONT(font.0 as *mut _).into()));
        let mut tm = TEXTMETRICW::default();
        let _ = GetTextMetricsW(dc, &mut tm);
        if let Some(prev) = prev {
            SelectObject(dc, prev);
        }
        ReleaseDC(Some(h), dc);
        (lines, (rc.bottom - rc.top) / tm.tmHeight.max(1))
    }
}

/// Shows the vertical scroll bar of a multi-line field only when its text does not fit, hides it otherwise. It
/// settles at once: showing the bar narrows the text (as many lines or more: still needed), hiding it widens it
/// (as many lines or fewer: still not needed).
unsafe fn fit_scroll_bar(h: HWND) {
    if FITTING.with(|f| f.replace(true)) {
        return;
    }
    unsafe {
        for _ in 0..3 {
            let (lines, room) = lines_and_room(h);
            let needed = lines > room;
            let shown = GetWindowLongW(h, GWL_STYLE) as u32 & WS_VSCROLL.0 != 0;
            if needed == shown {
                break;
            }
            let _ = windows::Win32::UI::Controls::ShowScrollBar(h, SB_VERT, needed);
            // everything fits again: the first line goes back to the top
            if !needed {
                let first = SendMessageW(h, EM_GETFIRSTVISIBLELINE, None, None).0 as isize;
                if first > 0 {
                    SendMessageW(h, EM_LINESCROLL, Some(WPARAM(0)), Some(LPARAM(-first)));
                }
            }
        }
    }
    FITTING.with(|f| f.set(false));
}

unsafe extern "system" fn edit_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, id: usize, multiline: usize) -> LRESULT {
    unsafe {
        if matches!(msg, WM_ERASEBKGND | WM_PAINT) && !GetPropW(h, GLASS_PROP).is_invalid() {
            // (nothing is erased first: `paint_whole` draws the background too)
            if msg == WM_PAINT {
                paint_whole(h);
                return LRESULT(0);
            }
            return LRESULT(1);
        }
    }
    let r = unsafe { edit_proc_inner(h, msg, wp, lp, id, multiline) };
    // a multi-line field shows its scroll bar only when its text is taller than it
    const RESHAPE: [u32; 14] = [
        WM_CHAR,
        WM_KEYDOWN,
        WM_PASTE,
        WM_CUT,
        WM_CLEAR,
        WM_UNDO,
        EM_UNDO,
        WM_SETTEXT,
        EM_REPLACESEL,
        WM_SIZE,
        WM_SETFONT,
        WM_IME_COMPOSITION,
        WM_IME_ENDCOMPOSITION,
        WM_WINDOWPOSCHANGED,
    ];
    if multiline != 0 && RESHAPE.contains(&msg) {
        unsafe { fit_scroll_bar(h) };
    }
    const REDRAW: [u32; 20] = [
        WM_CHAR,
        WM_KEYDOWN,
        WM_KEYUP,
        WM_LBUTTONDOWN,
        WM_LBUTTONUP,
        WM_LBUTTONDBLCLK,
        WM_PASTE,
        WM_CUT,
        WM_CLEAR,
        WM_UNDO,
        WM_SETTEXT,
        EM_REPLACESEL,
        EM_SETSEL,
        WM_IME_COMPOSITION,
        WM_IME_ENDCOMPOSITION,
        WM_SETFOCUS,
        WM_KILLFOCUS,
        WM_VSCROLL,
        WM_HSCROLL,
        WM_MOUSEWHEEL,
    ];
    let drag = msg == WM_MOUSEMOVE && wp.0 & 1 != 0;
    unsafe {
        if (drag || REDRAW.contains(&msg)) && !GetPropW(h, GLASS_PROP).is_invalid() {
            let _ = InvalidateRect(Some(h), None, true);
        }
    }
    r
}

unsafe fn edit_proc_inner(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, multiline: usize) -> LRESULT {
    unsafe {
        let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
        let multiline = multiline != 0;
        match msg {
            WM_KEYDOWN => {
                let vk = wp.0 as u16;
                // sur plusieurs lignes, Entrée et les flèches servent au texte : seuls Échap, Tab et Ctrl+Entrée sortent
                let leaves = if multiline {
                    vk == VK_ESCAPE.0 || vk == VK_TAB.0 || (vk == VK_RETURN.0 && ctrl)
                } else {
                    [VK_RETURN.0, VK_ESCAPE.0, VK_TAB.0, VK_UP.0, VK_DOWN.0, VK_F2.0, VK_F4.0].contains(&vk)
                };
                if leaves {
                    if let Ok(parent) = GetParent(h) {
                        SendMessageW(parent, WM_APP_EDIT_KEY, Some(wp), Some(LPARAM(0)));
                    }
                    return LRESULT(0);
                }
                if ctrl && vk == b'A' as u16 {
                    SendMessageW(h, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
                    return LRESULT(0);
                }
            }
            WM_CHAR => match wp.0 {
                // Entrée dans un texte de plusieurs lignes : une nouvelle ligne, que le contrôle ajoute lui-même
                0x0D if multiline => {}
                // Entrée, Échap, Tab, Ctrl+A, Ctrl+Entrée : déjà traités, et pas de « bip »
                0x0D | 0x1B | 0x09 | 0x01 | 0x0A => return LRESULT(0),
                // Ctrl+Retour arrière : efface le mot précédent
                0x7F => {
                    let (mut a, mut b) = (0u32, 0u32);
                    SendMessageW(h, EM_GETSEL, Some(WPARAM(&mut a as *mut u32 as usize)), Some(LPARAM(&mut b as *mut u32 as isize)));
                    if a == b {
                        let mut buf = vec![0u16; GetWindowTextLengthW(h) as usize + 1];
                        let n = GetWindowTextW(h, &mut buf) as usize;
                        let text = &buf[..n.min(a as usize)];
                        let is_sep = |c: u16| c == b' ' as u16 || c == b'\\' as u16 || c == b'/' as u16 || c == b'.' as u16;
                        let mut i = text.len();
                        while i > 0 && is_sep(text[i - 1]) {
                            i -= 1;
                        }
                        while i > 0 && !is_sep(text[i - 1]) {
                            i -= 1;
                        }
                        SendMessageW(h, EM_SETSEL, Some(WPARAM(i)), Some(LPARAM(a as isize)));
                    }
                    SendMessageW(h, EM_REPLACESEL, Some(WPARAM(1)), Some(LPARAM(w!("").as_ptr() as isize)));
                    return LRESULT(0);
                }
                _ => {}
            },
            WM_KILLFOCUS => {
                if let Ok(parent) = GetParent(h) {
                    let _ = PostMessageW(Some(parent), WM_APP_EDIT_BLUR, WPARAM(0), LPARAM(0));
                }
            }
            WM_NCDESTROY => {
                let _ = RemoveWindowSubclass(h, Some(edit_proc), 1);
            }
            _ => {}
        }
        DefSubclassProc(h, msg, wp, lp)
    }
}

impl Edit {
    pub fn create(parent: HWND, family: &str, multiline: bool) -> Option<Edit> {
        unsafe {
            let instance = GetModuleHandleW(None).ok()?;
            // (a multi-line field starts with its scroll bar, which `fit_scroll_bar` hides while the text fits)
            let style = if multiline { WS_VSCROLL | WINDOW_STYLE(ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) } else { WINDOW_STYLE(ES_AUTOHSCROLL) };
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("EDIT"),
                PCWSTR::null(),
                WS_CHILD | style,
                0,
                0,
                10,
                10,
                Some(parent),
                None,
                Some(instance.into()),
                None,
            )
            .ok()?;
            let _ = SetWindowSubclass(hwnd, Some(edit_proc), 1, multiline as usize);
            SendMessageW(hwnd, EM_SETMARGINS, Some(WPARAM(3)), Some(LPARAM(0)));
            Some(Edit {
                hwnd,
                font: Cell::new(HFONT::default()),
                font_px: Cell::new(0),
                brush: Cell::new(HBRUSH::default()),
                fg: Cell::new(Color::hex(0xffffff)),
                bg: Cell::new(Color::hex(0)),
                family: wz(family),
                line_h: Cell::new(18),
                multiline,
                dark: Cell::new(None),
                quiet: Cell::new(false),
                under: std::cell::RefCell::new(Vec::new()),
            })
        }
    }

    fn set_font(&self, px: i32) {
        if px == self.font_px.get() && !self.font.get().is_invalid() {
            return;
        }
        unsafe {
            let font = CreateFontW(
                -px,
                0,
                0,
                0,
                FW_NORMAL.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                0,
                PCWSTR(self.family.as_ptr()),
            );
            SendMessageW(self.hwnd, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
            let old = self.font.replace(font);
            if !old.is_invalid() {
                let _ = DeleteObject(old.into());
            }
            self.font_px.set(px);
            // hauteur d'une ligne de texte : le contrôle fait exactement cette hauteur, centré dans le champ
            let dc = GetDC(Some(self.hwnd));
            let prev = SelectObject(dc, font.into());
            let mut tm = TEXTMETRICW::default();
            let _ = GetTextMetricsW(dc, &mut tm);
            SelectObject(dc, prev);
            ReleaseDC(Some(self.hwnd), dc);
            self.line_h.set(tm.tmHeight.max(px));
        }
    }

    /// Place le contrôle : `r` est la zone de texte du champ, en DIP.
    pub fn place(&self, r: Rect, scale: f32) {
        if self.multiline {
            // plusieurs lignes : le contrôle remplit toute sa zone
            let px = |v: f32| (v * scale).round() as i32;
            unsafe {
                let _ = SetWindowPos(self.hwnd, None, px(r.x), px(r.y), px(r.w).max(10), px(r.h).max(10), SWP_NOZORDER | SWP_NOACTIVATE);
            }
            return;
        }
        let (x, w) = ((r.x * scale).round() as i32, (r.w * scale).round() as i32);
        let y = ((r.y + r.h / 2.0) * scale - self.line_h.get() as f32 / 2.0).round() as i32;
        unsafe {
            let _ = SetWindowPos(self.hwnd, None, x, y, w.max(10), self.line_h.get(), SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }

    fn set_bg(&self, bg: Color) {
        // (back to a plain colour: the glass under the field is forgotten)
        if !self.under.borrow().is_empty() {
            self.under.borrow_mut().clear();
            self.brush.set(self.swap_brush(HBRUSH::default()));
            unsafe {
                let _ = RemovePropW(self.hwnd, GLASS_PROP);
            }
        }
        if bg != self.bg.get() || self.brush.get().is_invalid() {
            unsafe {
                let old = self.brush.replace(CreateSolidBrush(COLORREF(bg.colorref())));
                if !old.is_invalid() {
                    let _ = DeleteObject(old.into());
                }
            }
        }
        self.bg.set(bg);
    }

    fn swap_brush(&self, new: HBRUSH) -> HBRUSH {
        let old = self.brush.replace(new);
        if !old.is_invalid() {
            unsafe {
                let _ = DeleteObject(old.into());
            }
        }
        new
    }

    /// Shared glass: the field sits on glass, whose colours only the drawing knows. The window gives the colours drawn
    /// under the field after each image (one per column of pixels); the field paints them as its background, its
    /// letters without a box, and is drawn again only when they changed.
    pub fn adopt(&self, cols: &[Color]) {
        if cols.is_empty() {
            return;
        }
        let pack = |c: &Color| ((c.r * 255.0).round() as u32) << 16 | ((c.g * 255.0).round() as u32) << 8 | (c.b * 255.0).round() as u32;
        // A field of several lines (a mail being written, a note) takes one colour, the mean of the glass under it:
        // Windows then redraws only what changes as one types, as on a plain theme. Drawing such a field whole
        // again at every key, as the one-line field below does, would flicker.
        if self.multiline {
            let n = cols.len() as f32;
            let mean =
                cols.iter().fold(Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }, |m, c| Color { r: m.r + c.r / n, g: m.g + c.g / n, b: m.b + c.b / n, a: 1.0 });
            let px = vec![pack(&mean)];
            if close(&self.under.borrow(), &px) {
                return;
            }
            unsafe {
                self.swap_brush(CreateSolidBrush(COLORREF(mean.colorref())));
                self.bg.set(mean);
                *self.under.borrow_mut() = px;
                let _ = InvalidateRect(Some(self.hwnd), None, true);
            }
            return;
        }
        let px: Vec<u32> = cols.iter().map(pack).collect();
        if close(&self.under.borrow(), &px) {
            return;
        }
        unsafe {
            let bmp = CreateBitmap(px.len() as i32, 1, 1, 32, Some(px.as_ptr() as *const _));
            if bmp.is_invalid() {
                return;
            }
            let brush = CreatePatternBrush(bmp);
            let _ = DeleteObject(bmp.into());
            if brush.is_invalid() {
                return;
            }
            self.swap_brush(brush);
            let n = cols.len() as f32;
            let mean =
                cols.iter().fold(Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }, |m, c| Color { r: m.r + c.r / n, g: m.g + c.g / n, b: m.b + c.b / n, a: 1.0 });
            self.bg.set(mean);
            *self.under.borrow_mut() = px;
            let _ = SetPropW(self.hwnd, GLASS_PROP, Some(windows::Win32::Foundation::HANDLE(1 as _)));
            let _ = InvalidateRect(Some(self.hwnd), None, true);
        }
    }

    /// The field's rectangle in its window, in pixels (x, y, width, height), when it is shown.
    pub fn rect_px(&self) -> Option<(u32, u32, u32, u32)> {
        if !self.visible() {
            return None;
        }
        unsafe {
            let mut r = RECT::default();
            GetWindowRect(self.hwnd, &mut r).ok()?;
            let parent = GetParent(self.hwnd).ok()?;
            let mut pts = [POINT { x: r.left, y: r.top }, POINT { x: r.right, y: r.bottom }];
            MapWindowPoints(None, Some(parent), &mut pts);
            let (x, y) = (pts[0].x.max(0), pts[0].y.max(0));
            let (w, h) = (pts[1].x - x, pts[1].y - y);
            (w > 0 && h > 0).then_some((x as u32, y as u32, w as u32, h as u32))
        }
    }

    pub fn show(&self, r: Rect, scale: f32, text: &str, st: &EditStyle) {
        self.set_font((st.size * scale).round() as i32);
        // (on shared glass, the glass last seen under the field until the next image says what it is now)
        if self.under.borrow().is_empty() || !super::look::glass() {
            self.set_bg(st.bg);
        }
        self.fg.set(st.fg);
        // la barre de défilement d'un texte de plusieurs lignes suit le thème : sombre sur un fond sombre
        let dark = st.bg.r * 0.299 + st.bg.g * 0.587 + st.bg.b * 0.114 < 0.5;
        if self.multiline && self.dark.replace(Some(dark)) != Some(dark) {
            unsafe {
                let _ = windows::Win32::UI::Controls::SetWindowTheme(self.hwnd, if dark { w!("DarkMode_Explorer") } else { w!("Explorer") }, PCWSTR::null());
            }
        }
        self.place(r, scale);
        unsafe {
            self.quiet.set(true);
            // un texte de plusieurs lignes s'écrit avec les fins de ligne de Windows
            let shown = if self.multiline { text.replace("\r\n", "\n").replace('\n', "\r\n") } else { text.to_string() };
            let text = shown.as_str();
            let _ = SetWindowTextW(self.hwnd, PCWSTR(wz(text).as_ptr()));
            let ph = wz(&st.placeholder);
            SendMessageW(self.hwnd, EM_SETCUEBANNER, Some(WPARAM(1)), Some(LPARAM(ph.as_ptr() as isize)));
            SendMessageW(self.hwnd, EM_SETPASSWORDCHAR, Some(WPARAM(if st.password { 0x25CF } else { 0 })), Some(LPARAM(0)));
            self.quiet.set(false);
            let end = text.encode_utf16().count();
            let (a, b) = st.select.unwrap_or((end, end));
            SendMessageW(self.hwnd, EM_SETSEL, Some(WPARAM(a.min(end))), Some(LPARAM(b.min(end) as isize)));
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = InvalidateRect(Some(self.hwnd), None, true);
            let _ = SetFocus(Some(self.hwnd));
        }
    }

    /// Remplace le texte sans prévenir l'application (elle vient de le décider), curseur à la fin.
    pub fn set_text(&self, text: &str) {
        // un texte de plusieurs lignes s'écrit avec les fins de ligne de Windows
        let shown = if self.multiline { text.replace("\r\n", "\n").replace('\n', "\r\n") } else { text.to_string() };
        let text = shown.as_str();
        unsafe {
            self.quiet.set(true);
            let _ = SetWindowTextW(self.hwnd, PCWSTR(wz(text).as_ptr()));
            self.quiet.set(false);
            let end = text.encode_utf16().count();
            SendMessageW(self.hwnd, EM_SETSEL, Some(WPARAM(end)), Some(LPARAM(end as isize)));
        }
    }

    /// Cache (points) ou montre le texte saisi : champ de mot de passe.
    pub fn mask(&self, on: bool) {
        unsafe {
            SendMessageW(self.hwnd, EM_SETPASSWORDCHAR, Some(WPARAM(if on { 0x25CF } else { 0 })), Some(LPARAM(0)));
            let _ = InvalidateRect(Some(self.hwnd), None, true);
        }
    }

    /// Redonne le clavier au champ.
    pub fn focus(&self) {
        unsafe {
            let _ = SetFocus(Some(self.hwnd));
        }
    }

    pub fn hide(&self) {
        unsafe {
            if IsWindowVisible(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }

    pub fn visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd) }.as_bool()
    }

    pub fn text(&self) -> String {
        unsafe {
            let mut buf = vec![0u16; GetWindowTextLengthW(self.hwnd) as usize + 1];
            let n = GetWindowTextW(self.hwnd, &mut buf) as usize;
            let text = String::from_utf16_lossy(&buf[..n]);
            if self.multiline { text.replace("\r\n", "\n") } else { text }
        }
    }

    /// Couleurs du contrôle, demandées par Windows avant chaque dessin (WM_CTLCOLOREDIT).
    pub fn colors(&self, dc: HDC) -> LRESULT {
        unsafe {
            SetTextColor(dc, COLORREF(self.fg.get().colorref()));
            SetBkColor(dc, COLORREF(self.bg.get().colorref()));
            // (on glass: the letters without a box, over the glass's own colours)
            if !self.under.borrow().is_empty() && !self.multiline {
                SetBkMode(dc, TRANSPARENT);
            }
        }
        LRESULT(self.brush.get().0 as isize)
    }
}

impl Drop for Edit {
    fn drop(&mut self) {
        unsafe {
            if !self.font.get().is_invalid() {
                let _ = DeleteObject(self.font.get().into());
            }
            if !self.brush.get().is_invalid() {
                let _ = DeleteObject(self.brush.get().into());
            }
        }
    }
}
