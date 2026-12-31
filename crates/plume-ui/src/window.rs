//! Une fenêtre Plume native : pas de barre de titre Windows (l'application dessine la sienne), mais le vrai cadre
//! du système, donc l'ombre, les coins arrondis de Windows 11, le redimensionnement et l'ancrage aux bords.
//!
//! L'application implémente [`Handler`] : elle dessine la fenêtre entière à partir de son état et reçoit les
//! événements. Ce qui ouvre une boucle modale (menu, glisser-déposer, boîte de dialogue) se lance par
//! [`Cx::after`], une fois l'application relâchée : Windows peut alors redessiner la fenêtre pendant ce temps.

use super::{
    access,
    canvas::Canvas,
    edit::{Edit, EditStyle, WM_APP_EDIT_BLUR, WM_APP_EDIT_KEY},
    geom::{Color, Pt, Rect, pt},
    gfx::Gfx,
    parts::Role,
};
use std::{
    any::Any,
    cell::{Cell, OnceCell, RefCell},
    rc::Rc,
};
use windows::{
    Win32::{
        Foundation::{ERROR_ACCESS_DENIED, ERROR_TIMEOUT, GetLastError, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, SetLastError, WIN32_ERROR, WPARAM},
        Graphics::{
            Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DwmFlush, DwmSetWindowAttribute},
            Gdi::{CreateSolidBrush, HDC, InvalidateRect, ScreenToClient, UpdateWindow, ValidateRect},
        },
        System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentProcessId},
        UI::{
            Controls::WM_MOUSELEAVE,
            HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
            Input::KeyboardAndMouse::{
                GetFocus, GetKeyState, GetKeyboardLayout, GetKeyboardLayoutList, HKL, MAPVK_VK_TO_VSC, MapVirtualKeyExW, ReleaseCapture, SetCapture, SetFocus,
                TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, ToUnicodeEx, TrackMouseEvent, VIRTUAL_KEY, VK_APPS, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_F10,
                VK_LCONTROL, VK_LEFT, VK_LSHIFT, VK_MENU, VK_RETURN, VK_RIGHT, VK_RMENU, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, Result, w},
};

/// Message interne : une tâche envoyée par un autre fil (lecture d'un dossier terminée, icône prête…).
const WM_APP_TASK: u32 = WM_APP + 1;
/// Marque des textes échangés entre deux lancements du programme (WM_COPYDATA).
const COPY_TEXT: usize = 0x504C_464D;
/// On a window: the number of the text it received last (see [`Window::hand`]).
const TOOK_PROP: PCWSTR = w!("PlumeTook");
/// In a mouse message: the left button is held.
const MK_LBUTTON: usize = 1;

/// The keys held with a key or a click. AltGr, which Windows says is Ctrl+Alt, is never `ctrl`: it is `alt` alone. The
/// same for Ctrl+Alt with a key that writes a character that way on the keyboard in use ("ą" on a Polish one).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
    /// Boutons latéraux de la souris.
    Back,
    Forward,
}

#[derive(Debug)]
pub enum Event {
    MouseMove {
        p: Pt,
        mods: Mods,
    },
    /// `clicks` vaut 2 pour un double-clic.
    MouseDown {
        p: Pt,
        button: Button,
        clicks: u8,
        mods: Mods,
    },
    MouseUp {
        p: Pt,
        button: Button,
        mods: Mods,
    },
    MouseLeave,
    /// Molette, en crans (positif : vers le haut ou vers la droite).
    Wheel {
        p: Pt,
        dx: f32,
        dy: f32,
        mods: Mods,
    },
    /// Touche enfoncée (code de touche virtuelle Windows).
    Key {
        vk: u16,
        mods: Mods,
        repeat: bool,
    },
    Char(char),
    /// La fenêtre devient active ou inactive.
    Active(bool),
    Resized,
    /// L'échelle de l'écran a changé (autre moniteur, réglage Windows).
    Scale,
    /// Windows a changé de thème clair / sombre.
    SystemTheme,
    Timer(usize),
    /// Un lecteur a été branché ou retiré.
    Devices,
    /// Texte envoyé par un autre lancement du programme (sa ligne de commande) : voir [`Window::send_text`].
    Opened(String),
    /// Le texte du champ de saisie a changé (frappe, coller, effacer).
    EditChanged(String),
    /// Touche que le champ de saisie laisse à l'application : Entrée, Échap, Tab, flèches haut et bas, F2, F4.
    EditKey {
        vk: u16,
        mods: Mods,
    },
    /// Le champ de saisie a perdu le focus (clic ailleurs, autre fenêtre).
    EditBlur,
    /// La fenêtre va se fermer.
    Close,
    /// The Windows session is ending (sign out, restart, shut down), or Plume Suite is about to replace the program:
    /// write now what is not on the disk yet. Windows ends the program when the event returns, or a few seconds later.
    EndSession,
    /// The taskbar was made again (Explorer restarted): the icons near the clock are gone, each app adds its own back.
    TaskbarCreated,
}

/// Ce que le pointeur survole, pour Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    /// Zone vide de la barre de titre : on y attrape la fenêtre.
    Caption,
    /// Bouton ou onglet de la barre de titre.
    Control,
    /// Le bouton « agrandir » : Windows 11 y montre ses dispositions d'ancrage au survol.
    MaxButton,
    Client,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cursor {
    Arrow,
    Hand,
    SizeWE,
    SizeNS,
    /// Over text that can be selected.
    Text,
    /// Aiming at a point (choosing an area, drawing).
    Cross,
    /// Over something that can be moved in every direction.
    SizeAll,
    /// Corners: top left and bottom right, top right and bottom left.
    SizeNWSE,
    SizeNESW,
}

pub struct PaintCx {
    /// Taille de la fenêtre en DIP.
    pub w: f32,
    pub h: f32,
    pub active: bool,
    pub maximized: bool,
    /// À mettre à vrai pour redessiner à l'image suivante (animation en cours).
    pub animate: bool,
}

pub trait Handler: 'static {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx);
    fn event(&mut self, ev: Event, cx: &mut Cx);
    fn area(&self, p: Pt) -> Area;
    fn cursor(&self, _p: Pt) -> Cursor {
        Cursor::Arrow
    }
    /// The left button was pressed here, and no `MouseUp` will come: it was released where the window hears nothing (a
    /// question of Windows, the lock screen, another program in front), or another window took the mouse. What was being
    /// dragged goes back where it was: nobody chose where to drop it.
    fn drag_lost(&mut self, _cx: &mut Cx) {}
    /// The window is in front again, and the text field that had the keyboard when it was left (`EditBlur` said so) has
    /// it once more: for an app that keeps where the keyboard is. After `Active(true)`.
    fn field_back(&mut self, _cx: &mut Cx) {}
    fn as_any(&mut self) -> &mut dyn Any;
}

type After = Box<dyn FnOnce(&Window)>;
type Task = Box<dyn FnOnce(&mut dyn Handler, &mut Cx) + Send>;

/// Ce qu'un événement peut demander à la fenêtre.
pub struct Cx {
    pub window: Window,
    pub scale: f32,
    repaint: bool,
    handled: bool,
    capture: Option<bool>,
    timers: Vec<(usize, Option<u32>)>,
    after: Vec<After>,
}

impl Cx {
    fn new(hwnd: HWND, scale: f32) -> Cx {
        Cx { window: Window { hwnd }, scale, repaint: false, handled: false, capture: None, timers: vec![], after: vec![] }
    }
    /// Redessiner la fenêtre.
    pub fn repaint(&mut self) {
        self.repaint = true;
    }
    /// La touche a été traitée (Windows ne fera rien de plus avec).
    pub fn handled(&mut self) {
        self.handled = true;
    }
    /// Garder (ou rendre) la souris : les déplacements continuent d'arriver hors de la fenêtre.
    pub fn capture(&mut self, on: bool) {
        self.capture = Some(on);
    }
    /// Minuteur répétitif (`None` l'arrête).
    pub fn timer(&mut self, id: usize, ms: Option<u32>) {
        self.timers.push((id, ms));
    }
    /// À faire une fois l'événement traité : tout ce qui bloque (menu, glisser-déposer, dialogue).
    pub fn after(&mut self, f: impl FnOnce(&Window) + 'static) {
        self.after.push(Box::new(f));
    }
    pub fn sender(&self) -> Sender {
        self.window.sender()
    }
}

/// Poignée d'une fenêtre (copiable, valable sur le fil de l'interface).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub hwnd: HWND,
}

/// De quoi envoyer du travail terminé au fil de l'interface depuis un autre fil.
#[derive(Clone, Copy, Debug)]
pub struct Sender(isize);
// SAFETY: un HWND est un simple identifiant ; PostMessage est utilisable depuis n'importe quel fil
unsafe impl Send for Sender {}
unsafe impl Sync for Sender {}

impl Sender {
    /// Exécute `f` sur le fil de l'interface. Faux si la fenêtre n'existe plus.
    pub fn send(&self, f: impl FnOnce(&mut dyn Handler, &mut Cx) + Send + 'static) -> bool {
        let task: Box<Task> = Box::new(Box::new(f));
        let raw = Box::into_raw(task);
        let ok = unsafe { PostMessageW(Some(HWND(self.0 as _)), WM_APP_TASK, WPARAM(0), LPARAM(raw as isize)) }.is_ok();
        if !ok {
            drop(unsafe { Box::from_raw(raw) });
        }
        ok
    }
}

/// Regard sur les messages de la fenêtre, le temps d'un menu du shell (il dessine lui-même certains sous-menus).
pub type Hook = Rc<dyn Fn(u32, WPARAM, LPARAM) -> Option<LRESULT>>;

/// What became of a text sent to another window ([`Window::hand`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Handed {
    Taken,
    /// Its app is closing, or too busy: it can be asked again.
    NotNow,
    /// It never will: it runs as administrator, and this program does not.
    Refused,
}

struct State {
    handler: RefCell<Box<dyn Handler>>,
    canvas: RefCell<Canvas>,
    min: (f32, f32),
    tracking: Cell<bool>,
    /// Comme `tracking`, pour la souris sur le bouton « agrandir » (zone non cliente pour Windows).
    tracking_nc: Cell<bool>,
    active: Cell<bool>,
    /// Première moitié d'une paire de substitution UTF-16 reçue par WM_CHAR.
    high: Cell<u16>,
    /// Alt+touche traité : le WM_SYSCHAR qui suit ne doit pas faire sonner Windows.
    mute_syschar: Cell<bool>,
    /// Le champ de saisie, créé à la première utilisation ; et celui de plusieurs lignes, de même.
    edit: OnceCell<Option<Edit>>,
    edit_multi: OnceCell<Option<Edit>>,
    /// Le champ ouvert en dernier est celui de plusieurs lignes.
    multi: Cell<bool>,
    font: &'static str,
    hook: RefCell<Option<Hook>>,
    /// Tasks that arrived while the application was busy (a dialog opened inside its event): they run, in order, once
    /// it is free again.
    waiting: RefCell<std::collections::VecDeque<Task>>,
    /// The control the keyboard is on (its key), shown by a ring: since Tab was pressed, until the mouse is.
    ring: Cell<Option<u64>>,
    /// Where it was when it went by itself (Escape, a control that is gone): Tab brings it back there. True: a menu or a
    /// dialog hides that control, and the ring is back by itself once it is closed.
    ring_was: Cell<Option<(u64, bool)>>,
    /// It is on a row of a list that has its own keys: where that list is.
    ring_list: Cell<Option<Rect>>,
    /// The control under the pointer that has a tooltip, whether it is shown, and when the last one was.
    tip: Cell<Option<u64>>,
    tip_shown: Cell<bool>,
    tip_last: Cell<Option<std::time::Instant>>,
    /// Images in a row that did not reach the screen (no drawing surface, or lost while drawing).
    missed: Cell<u32>,
    /// Hidden for long ([`create_hidden`], [`Window::rest`]): nothing is drawn until it is shown.
    asleep: Cell<bool>,
    /// The left button went down in this window and has not come up yet ([`Handler::drag_lost`]).
    left: Cell<bool>,
    /// Minimized, until `WM_SIZE` says otherwise.
    shrunk: Cell<bool>,
    /// `Event::Close` was sent: the window goes, whatever the app is still finishing.
    closing: Cell<bool>,
}

impl State {
    /// Le champ de saisie en service : celui d'une ligne, ou celui de plusieurs.
    fn edit(&self) -> Option<&Edit> {
        if self.multi.get() { &self.edit_multi } else { &self.edit }.get().and_then(|e| e.as_ref())
    }
}

thread_local! {
    static WINDOWS: Cell<usize> = const { Cell::new(0) };
}

fn state<'a>(hwnd: HWND) -> Option<&'a State> {
    let p = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const State;
    // SAFETY: le pointeur est posé par `create` et retiré dans WM_NCDESTROY, toujours sur ce fil
    unsafe { p.as_ref() }
}

/// La taille de l'interface choisie dans Plume Suite (1.0 : celle de Windows), en bits ; 0 : pas encore lue.
static ZOOM: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// La taille de l'interface : un zoom de toutes les fenêtres du kit par-dessus l'échelle de l'écran (les mesures en
/// DIP ne changent pas, tout est plus grand ou plus petit). Lue une fois dans le choix de Plume Suite (`look`).
pub fn zoom() -> f32 {
    use std::sync::atomic::Ordering;
    let bits = ZOOM.load(Ordering::Relaxed);
    if bits != 0 {
        return f32::from_bits(bits);
    }
    let z = super::look::scale();
    ZOOM.store(z.to_bits(), Ordering::Relaxed);
    z
}

/// Change la taille de l'interface pour les fenêtres à venir ; une fenêtre ouverte suit par [`Window::rezoom`].
pub fn set_zoom(z: f32) {
    let z = if z.is_finite() && z > 0.0 { z.clamp(0.5, 3.0) } else { 1.0 };
    ZOOM.store(z.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

/// Pixels réels par DIP dans cette fenêtre : l'échelle de l'écran fois la taille choisie.
fn scale_of(hwnd: HWND) -> f32 {
    unsafe { GetDpiForWindow(hwnd) as f32 / 96.0 * zoom() }
}

/// L'espace de travail (sans la barre des tâches) de l'écran de la fenêtre, en pixels.
fn work_area(hwnd: HWND) -> Option<RECT> {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi) }.as_bool().then_some(mi.rcWork)
}

/// La taille minimale en pixels : celle demandée par l'appli, sans jamais dépasser l'écran.
fn min_px(hwnd: HWND, min: (f32, f32)) -> (i32, i32) {
    let s = scale_of(hwnd);
    let (mut w, mut h) = ((min.0 * s) as i32, (min.1 * s) as i32);
    if let Some(r) = work_area(hwnd) {
        w = w.min(r.right - r.left);
        h = h.min(r.bottom - r.top);
    }
    (w, h)
}

fn held(vk: u16) -> bool {
    (unsafe { GetKeyState(vk as i32) }) < 0
}

/// AltGr is held (Windows adds a left Ctrl to the right Alt on the keyboards that have one).
fn altgr() -> bool {
    held(VK_RMENU.0) && held(VK_CONTROL.0)
}

fn mods() -> Mods {
    Mods { ctrl: held(VK_CONTROL.0) && !altgr(), shift: held(VK_SHIFT.0), alt: held(VK_MENU.0) }
}

/// [`Mods`] for the key `vk`: AltGr, or Ctrl+Alt used in its place, writes a character, it is not a shortcut.
pub fn mods_for(vk: u16) -> Mods {
    let m = mods();
    let typing = m.ctrl && m.alt && writes(vk, m.shift, unsafe { GetKeyboardLayout(0) }).is_some();
    Mods { ctrl: m.ctrl && !typing, ..m }
}

/// The character that Ctrl+Alt (AltGr) with the key `vk` writes on the keyboard `layout`, if any; a dead key counts.
fn writes(vk: u16, shift: bool, layout: HKL) -> Option<char> {
    let mut keys = [0u8; 256];
    for k in [VK_CONTROL, VK_LCONTROL, VK_MENU, VK_RMENU] {
        keys[k.0 as usize] = 0x80;
    }
    if shift {
        keys[VK_SHIFT.0 as usize] = 0x80;
        keys[VK_LSHIFT.0 as usize] = 0x80;
    }
    let mut out = [0u16; 8];
    // (4: what the person is typing, a dead key for example, is left as it is)
    let n = unsafe { ToUnicodeEx(vk as u32, MapVirtualKeyExW(vk as u32, MAPVK_VK_TO_VSC, Some(layout)), &keys, &mut out, 4, Some(layout)) };
    let n = n.unsigned_abs() as usize;
    char::decode_utf16(out[..n.min(out.len())].iter().copied()).next()?.ok().filter(|c| !c.is_control())
}

/// A global shortcut Ctrl+Alt+`vk` would take this character away from every program: AltGr writes it on one of the
/// keyboards installed in Windows (Ctrl+Alt+A and "ą" on a Polish one). `None`: the shortcut is free to use.
pub fn altgr_character(vk: u16, shift: bool) -> Option<char> {
    unsafe {
        let mut all = vec![HKL::default(); GetKeyboardLayoutList(None).max(0) as usize];
        let n = GetKeyboardLayoutList(Some(&mut all)).max(0) as usize;
        all.iter().take(n).find_map(|&l| writes(vk, shift, l))
    }
}

/// Position du pointeur (coordonnées client en pixels dans LPARAM) en DIP.
fn client_pt(hwnd: HWND, lp: LPARAM) -> Pt {
    let s = scale_of(hwnd);
    pt((lp.0 & 0xffff) as i16 as f32 / s, ((lp.0 >> 16) & 0xffff) as i16 as f32 / s)
}

/// Position écran (pixels dans LPARAM) en DIP dans la fenêtre.
fn screen_pt(hwnd: HWND, lp: LPARAM) -> Pt {
    let mut p = POINT { x: (lp.0 & 0xffff) as i16 as i32, y: ((lp.0 >> 16) & 0xffff) as i16 as i32 };
    unsafe {
        let _ = ScreenToClient(hwnd, &mut p);
    }
    let s = scale_of(hwnd);
    pt(p.x as f32 / s, p.y as f32 / s)
}

impl Window {
    pub fn sender(&self) -> Sender {
        Sender(self.hwnd.0 as isize)
    }

    /// Donne la main à l'application (hors de tout événement en cours). None si elle est déjà occupée.
    pub fn with<R>(&self, f: impl FnOnce(&mut dyn Handler, &mut Cx) -> R) -> Option<R> {
        let st = state(self.hwnd)?;
        let mut cx = Cx::new(self.hwnd, scale_of(self.hwnd));
        let r = {
            let mut h = st.handler.try_borrow_mut().ok()?;
            f(h.as_mut(), &mut cx)
        };
        wake(self.hwnd, st);
        finish(self.hwnd, cx);
        Some(r)
    }

    pub fn repaint(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    /// The control the keyboard is on ([`super::parts::key_of`] its id), while its ring shows: which of two lists the
    /// arrows are for, for example.
    pub fn ring(&self) -> Option<u64> {
        state(self.hwnd).and_then(|s| s.ring.get())
    }
    /// The window is hidden, maybe for hours: its drawing surface and its pictures are given back to Windows. The next
    /// image makes them again.
    pub fn rest(&self) {
        if let Some(st) = state(self.hwnd)
            && let Ok(mut c) = st.canvas.try_borrow_mut()
        {
            c.rest();
            st.asleep.set(true);
        }
    }
    /// Pictures the app drew and does without now: forgotten at once, even while the window is minimized (it then draws no
    /// image in which to forget them).
    pub fn forget_images(&self, keys: &[u64]) {
        if let Some(st) = state(self.hwnd)
            && let Ok(mut c) = st.canvas.try_borrow_mut()
        {
            keys.iter().for_each(|k| c.forget_image(*k));
            self.let_go(&c);
        }
    }
    /// What was just released is given back to Windows, which waits for the next image: an empty one if nobody sees the
    /// window, else the usual one.
    fn let_go(&self, c: &Canvas) {
        if unsafe { IsIconic(self.hwnd).as_bool() || !IsWindowVisible(self.hwnd).as_bool() } {
            c.empty_image();
        } else {
            self.repaint();
        }
    }
    /// No glass is shown any more, for a while at least: what it was drawn with is given back (`Canvas::glass`).
    pub fn glass_rest(&self) {
        if let Some(st) = state(self.hwnd)
            && let Ok(mut c) = st.canvas.try_borrow_mut()
        {
            c.glass_rest();
            self.let_go(&c);
        }
    }
    /// Takes the ring away: the app itself moved the keyboard elsewhere (Ctrl+F opened a search field).
    pub fn ring_off(&self) {
        if let Some(s) = state(self.hwnd) {
            s.ring.set(None);
            s.ring_was.set(None);
            self.repaint();
        }
    }
    pub fn is_maximized(&self) -> bool {
        unsafe { IsZoomed(self.hwnd) }.as_bool()
    }

    pub fn minimize(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
        }
    }

    pub fn toggle_maximize(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, if self.is_maximized() { SW_RESTORE } else { SW_MAXIMIZE });
        }
    }

    pub fn close(&self) {
        unsafe {
            let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }

    pub fn set_title(&self, title: &str) {
        let t: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
        unsafe {
            let _ = SetWindowTextW(self.hwnd, windows::core::PCWSTR(t.as_ptr()));
        }
    }

    /// Cadre et ombre de Windows en sombre ou en clair.
    pub fn set_dark(&self, dark: bool) {
        let v: i32 = dark as i32;
        unsafe {
            let _ = DwmSetWindowAttribute(self.hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &v as *const i32 as _, 4);
        }
    }

    /// Point de la fenêtre (DIP) en coordonnées écran (pixels), pour placer un menu.
    pub fn to_screen(&self, p: Pt) -> (i32, i32) {
        let s = scale_of(self.hwnd);
        let mut q = POINT { x: (p.x * s).round() as i32, y: (p.y * s).round() as i32 };
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::ClientToScreen(self.hwnd, &mut q);
        }
        (q.x, q.y)
    }

    pub fn scale(&self) -> f32 {
        scale_of(self.hwnd)
    }

    /// La taille de l'interface a changé ([`set_zoom`]) : la fenêtre redessine tout à la nouvelle taille, garde sa
    /// place à l'écran et grandit seulement si elle devient plus petite que son minimum. À appeler hors d'un
    /// événement (`cx.after`).
    pub fn rezoom(&self) {
        let Some(st) = state(self.hwnd) else { return };
        if let Ok(mut c) = st.canvas.try_borrow_mut() {
            c.set_dpi_f(unsafe { GetDpiForWindow(self.hwnd) } as f32 * zoom());
        }
        if !self.is_maximized() && !self.is_minimized() {
            let mut r = RECT::default();
            unsafe {
                let _ = GetWindowRect(self.hwnd, &mut r);
            }
            let (mw, mh) = min_px(self.hwnd, st.min);
            let (w, h) = ((r.right - r.left).max(mw), (r.bottom - r.top).max(mh));
            if (w, h) != (r.right - r.left, r.bottom - r.top) {
                // plus grande : elle reste dans l'écran
                let (mut x, mut y) = (r.left, r.top);
                if let Some(a) = work_area(self.hwnd) {
                    x = x.min(a.right - w).max(a.left);
                    y = y.min(a.bottom - h).max(a.top);
                }
                unsafe {
                    let _ = SetWindowPos(self.hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
                }
            }
        }
        dispatch(self.hwnd, st, Event::Scale);
        self.repaint();
    }

    /// Point de l'écran (pixels) en coordonnées de la fenêtre (DIP).
    pub fn from_screen(&self, x: i32, y: i32) -> Pt {
        let mut p = POINT { x, y };
        unsafe {
            let _ = ScreenToClient(self.hwnd, &mut p);
        }
        let s = scale_of(self.hwnd);
        pt(p.x as f32 / s, p.y as f32 / s)
    }

    /// Position à retrouver au prochain lancement.
    pub fn placement(&self) -> Option<Placement> {
        let mut wp = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        unsafe { GetWindowPlacement(self.hwnd, &mut wp) }.ok()?;
        let r = wp.rcNormalPosition;
        Some(Placement { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top, maximized: maximized(&wp) })
    }

    pub fn is_active(&self) -> bool {
        unsafe { GetForegroundWindow() == self.hwnd }
    }

    pub fn is_minimized(&self) -> bool {
        unsafe { IsIconic(self.hwnd) }.as_bool()
    }

    /// Minuteur répétitif de la fenêtre (`None` l'arrête) ; il arrive par `Event::Timer`.
    pub fn timer(&self, id: usize, ms: Option<u32>) {
        unsafe {
            match ms {
                Some(ms) => {
                    SetTimer(Some(self.hwnd), id, ms, None);
                }
                None => {
                    let _ = KillTimer(Some(self.hwnd), id);
                }
            }
        }
    }

    /// Passe la fenêtre au premier plan (restaurée si elle était réduite).
    pub fn bring_to_front(&self) {
        unsafe {
            if IsIconic(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(self.hwnd);
        }
    }

    /// Ouvre le champ de saisie sur `r` (zone de texte, en DIP) et lui donne le clavier.
    pub fn edit_show(&self, r: Rect, text: &str, style: &EditStyle) {
        let Some(st) = state(self.hwnd) else { return };
        // un seul champ à la fois : l'autre se ferme
        if st.multi.get() != style.multiline
            && let Some(other) = st.edit()
        {
            other.hide();
        }
        st.multi.set(style.multiline);
        let cell = if style.multiline { &st.edit_multi } else { &st.edit };
        if let Some(e) = cell.get_or_init(|| Edit::create(self.hwnd, st.font, style.multiline)) {
            e.show(r, scale_of(self.hwnd), text, style);
        }
    }

    /// Déplace le champ de saisie ouvert (la fenêtre a changé de taille).
    pub fn edit_place(&self, r: Rect) {
        if let Some(e) = state(self.hwnd).and_then(|st| st.edit()) {
            e.place(r, scale_of(self.hwnd));
        }
    }

    /// Ferme le champ de saisie et rend le clavier à la fenêtre.
    pub fn edit_hide(&self) {
        if let Some(e) = state(self.hwnd).and_then(|st| st.edit()) {
            unsafe {
                if GetFocus() == e.hwnd {
                    let _ = SetFocus(Some(self.hwnd));
                }
            }
            e.hide();
        }
    }

    pub fn edit_visible(&self) -> bool {
        state(self.hwnd).and_then(|st| st.edit()).is_some_and(|e| e.visible())
    }

    /// Texte du champ de saisie ouvert.
    pub fn edit_text(&self) -> Option<String> {
        state(self.hwnd).and_then(|st| st.edit()).filter(|e| e.visible()).map(|e| e.text())
    }

    /// Cache ou montre le texte du champ de saisie ouvert (mot de passe).
    pub fn edit_mask(&self, on: bool) {
        if let Some(e) = state(self.hwnd).and_then(|st| st.edit()) {
            e.mask(on);
        }
    }

    /// Redonne le clavier au champ de saisie ouvert.
    pub fn edit_focus(&self) {
        if let Some(e) = state(self.hwnd).and_then(|st| st.edit()).filter(|e| e.visible()) {
            e.focus();
        }
    }

    /// Remplace le texte du champ de saisie ouvert, sans événement `EditChanged`.
    pub fn edit_set_text(&self, text: &str) {
        if let Some(e) = state(self.hwnd).and_then(|st| st.edit()) {
            e.set_text(text);
        }
    }

    /// Place un texte dans le presse-papiers. Faux si Windows n'a pas voulu.
    pub fn copy_text(&self, text: &str) -> bool {
        use windows::Win32::{
            Foundation::HANDLE,
            System::{
                DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
                Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
            },
        };
        let data: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
        unsafe {
            // (another program, a clipboard history for example, may be reading it at this very moment)
            let mut tries = 0;
            while OpenClipboard(Some(self.hwnd)).is_err() {
                tries += 1;
                if tries == 6 {
                    return false;
                }
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
            let _ = EmptyClipboard();
            let mut ok = false;
            if let Ok(mem) = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2) {
                let p = GlobalLock(mem) as *mut u16;
                if !p.is_null() {
                    std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
                    let _ = GlobalUnlock(mem);
                    // 13 : texte Unicode ; le presse-papiers devient propriétaire de la mémoire
                    ok = SetClipboardData(13, Some(HANDLE(mem.0))).is_ok();
                }
            }
            let _ = CloseClipboard();
            ok
        }
    }

    /// Ouvre un fichier ou une adresse web avec l'application que Windows lui associe.
    pub fn open(&self, target: &str) -> bool {
        use windows::Win32::UI::Shell::ShellExecuteW;
        let wide: Vec<u16> = target.encode_utf16().chain(Some(0)).collect();
        unsafe { ShellExecuteW(Some(self.hwnd), w!("open"), windows::core::PCWSTR(wide.as_ptr()), None, None, SW_SHOWNORMAL).0 as usize > 32 }
    }

    /// Marque la fenêtre d'un nom, pour qu'un autre lancement du programme la retrouve ([`find`]).
    pub fn mark(&self, id: &str) {
        let name: Vec<u16> = id.encode_utf16().chain(Some(0)).collect();
        unsafe {
            let _ = SetPropW(self.hwnd, windows::core::PCWSTR(name.as_ptr()), Some(windows::Win32::Foundation::HANDLE(1 as _)));
        }
    }

    /// Takes that name off: this copy is about to start another one in its place (as administrator), which then waits for
    /// it to end instead of handing it what it was asked.
    pub fn unmark(&self, id: &str) {
        unsafe {
            let _ = RemovePropW(self.hwnd, &windows::core::HSTRING::from(id));
        }
    }

    /// Envoie un texte à cette fenêtre (d'un autre processus) : elle le reçoit par `Event::Opened`.
    /// Lui donne aussi le droit de passer au premier plan. Faux si elle ne répond pas dans les cinq secondes.
    pub fn send_text(&self, text: &str) -> bool {
        self.hand(text) == Handed::Taken
    }

    /// [`Window::send_text`], and why it was not taken.
    pub(crate) fn hand(&self, text: &str) -> Handed {
        self.hand_within(text, 5000)
    }

    fn hand_within(&self, text: &str, ms: u32) -> Handed {
        use std::sync::atomic::{AtomicU32, Ordering};
        use windows::Win32::System::DataExchange::COPYDATASTRUCT;
        // the number of this text: this process, and how many it has sent
        static SENT: AtomicU32 = AtomicU32::new(0);
        let data = COPYDATASTRUCT { dwData: COPY_TEXT, cbData: text.len() as u32, lpData: text.as_ptr() as *mut _ };
        unsafe {
            let mut pid = 0u32;
            GetWindowThreadProcessId(self.hwnd, Some(&mut pid));
            let _ = AllowSetForegroundWindow(pid);
            let mut result = 0usize;
            let number = GetCurrentProcessId() as usize | (SENT.fetch_add(1, Ordering::Relaxed) as usize) << 32;
            SetLastError(WIN32_ERROR(0));
            let sent = SendMessageTimeoutW(
                self.hwnd,
                WM_COPYDATA,
                WPARAM(number),
                LPARAM(&data as *const COPYDATASTRUCT as isize),
                SMTO_ABORTIFHUNG,
                ms,
                Some(&mut result),
            );
            if sent.0 != 0 {
                return if result == 1 { Handed::Taken } else { Handed::NotNow };
            }
            match GetLastError() {
                ERROR_ACCESS_DENIED => Handed::Refused,
                // (no answer in time: it is still at it, for a long file; or it was too busy to hear, and never will)
                ERROR_TIMEOUT if GetPropW(self.hwnd, TOOK_PROP).0 as usize == number => Handed::Taken,
                _ => Handed::NotNow,
            }
        }
    }

    /// Installe (ou retire) un regard sur les messages de la fenêtre.
    pub fn set_hook(&self, hook: Option<Hook>) {
        if let Some(st) = state(self.hwnd) {
            *st.hook.borrow_mut() = hook;
        }
    }
}

/// Applique ce que l'événement a demandé. Renvoie vrai si l'événement a été traité.
fn finish(hwnd: HWND, cx: Cx) -> bool {
    unsafe {
        match cx.capture {
            Some(true) => {
                SetCapture(hwnd);
            }
            Some(false) => {
                release(hwnd);
            }
            None => {}
        }
        for (id, ms) in cx.timers {
            match ms {
                Some(ms) => {
                    SetTimer(Some(hwnd), id, ms, None);
                }
                None => {
                    let _ = KillTimer(Some(hwnd), id);
                }
            }
        }
        if cx.repaint {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }
    let win = Window { hwnd };
    for f in cx.after {
        f(&win);
    }
    cx.handled
}

/// Gives the mouse back: the drag is over, nothing is lost.
fn release(hwnd: HWND) {
    // (first: Windows says at once that the mouse is gone)
    if let Some(st) = state(hwnd) {
        st.left.set(false);
    }
    unsafe {
        let _ = ReleaseCapture();
    }
}

/// The press that was going on, if any, will get no `MouseUp`: the app hears it.
fn drag_lost(hwnd: HWND) {
    let Some(st) = state(hwnd).filter(|st| st.left.replace(false)) else { return };
    tell_soon(hwnd, st, |h, cx| h.drag_lost(cx));
}

/// Tells the app now, or right after the event it is in the middle of (it opened a dialog).
fn tell_soon(hwnd: HWND, st: &State, what: fn(&mut dyn Handler, &mut Cx)) {
    if st.handler.try_borrow_mut().is_ok() {
        tell(hwnd, st, what);
    } else {
        st.waiting.borrow_mut().push_back(Box::new(what));
    }
}

/// The text field `hwnd` holds has lost the keyboard to the window `to` (none: another program's). Lost with its whole
/// window, and not left for another place of it, it has the keyboard again once the window is back.
pub(super) fn field_left(hwnd: HWND, to: HWND) {
    if let Some(e) = state(hwnd).and_then(|st| st.edit()) {
        e.away.set(to.is_invalid() || unsafe { GetAncestor(to, GA_ROOT) } != hwnd);
    }
}

/// The window has the keyboard: if it left with its text field ([`field_left`]), the field takes it, and the app hears it.
fn field_back(hwnd: HWND) -> bool {
    // (coming back from the taskbar: Windows gives the keyboard to the window again once it has its size)
    let Some(st) = state(hwnd).filter(|st| !st.shrunk.get()) else { return false };
    let Some(e) = st.edit().filter(|e| e.open()) else { return false };
    let away = e.away.get();
    if !away && unsafe { GetFocus() } != e.hwnd {
        return false;
    }
    e.focus();
    if away && let Some(st) = state(hwnd) {
        tell_soon(hwnd, st, |h, cx| h.field_back(cx));
    }
    true
}

fn dispatch(hwnd: HWND, st: &State, ev: Event) -> bool {
    tell(hwnd, st, |h, cx| h.event(ev, cx))
}

fn tell(hwnd: HWND, st: &State, what: impl FnOnce(&mut dyn Handler, &mut Cx)) -> bool {
    let mut cx = Cx::new(hwnd, scale_of(hwnd));
    match st.handler.try_borrow_mut() {
        Ok(mut h) => what(h.as_mut(), &mut cx),
        Err(_) => return false, // réentrance : l'application traite déjà un événement
    }
    wake(hwnd, st);
    finish(hwnd, cx)
}

/// The application is free again: if tasks arrived meanwhile, one message (no task in it) has them run at the next
/// turn of the message loop, the application's or a dialog's.
fn wake(hwnd: HWND, st: &State) {
    if st.waiting.try_borrow().is_ok_and(|q| !q.is_empty()) {
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_APP_TASK, WPARAM(0), LPARAM(0));
        }
    }
}

/// Runs the waiting tasks, oldest first, as long as the application is free.
fn run_waiting(hwnd: HWND) {
    // (the state is looked up again after each task: the window may be gone)
    while let Some(st) = state(hwnd) {
        let mut cx = Cx::new(hwnd, scale_of(hwnd));
        {
            let Ok(mut h) = st.handler.try_borrow_mut() else { return };
            let Some(task) = st.waiting.borrow_mut().pop_front() else { return };
            task(h.as_mut(), &mut cx);
        }
        finish(hwnd, cx);
    }
}

fn paint(hwnd: HWND, st: &State) {
    unsafe {
        let _ = ValidateRect(Some(hwnd), None);
        // (minimized, Windows still asks for images, of the size of a title: no page can be laid out in that, and
        // nobody would see it. WM_SIZE draws the window when it comes back)
        if IsIconic(hwnd).as_bool() {
            return;
        }
    }
    let (animate, shown, news) = {
        let (Ok(mut h), Ok(mut c)) = (st.handler.try_borrow_mut(), st.canvas.try_borrow_mut()) else { return };
        // (no surface for now: the window stays, with its last image, and the app is not asked to draw)
        if !c.ready() {
            missed(hwnd, st);
            return;
        }
        let (w, hgt) = c.size();
        let mut cx = PaintCx { w, h: hgt, active: st.active.get(), maximized: unsafe { IsZoomed(hwnd) }.as_bool(), animate: false };
        #[cfg(feature = "test-hook")]
        let started = std::time::Instant::now();
        c.begin();
        c.parts.reading = access::on();
        // (Glass chosen in Plume Suite: the soft background first, the app's surfaces become panes over it)
        c.shared_begin();
        h.paint(&mut c, &mut cx);
        over_the_app(st, &mut c, &cx);
        c.parts.end();
        cx.animate |= c.parts.moving;
        let news = access::publish(hwnd, &c.parts.nodes, c.parts.floor, st.ring.get().or(c.parts.here), c.scale());
        // (shared glass: a text field of Windows takes the colour of the glass drawn under it)
        if let Some(e) = st.edit()
            && let Some(px) = e.rect_px()
        {
            let s = c.scale();
            let p = pt((px.0 as f32 + px.2 as f32 / 2.0) / s, (px.1 as f32 + px.3 as f32 / 2.0) / s);
            if let Some(n) = c.parts.nodes.iter().rev().find(|n| n.role == Role::Field && n.rect.contains(p)) {
                access::name_edit(e.hwnd, &n.name);
            }
            if let Some(under) = c.shared_under(px) {
                e.adopt(&under);
            }
        }
        #[cfg(feature = "test-hook")]
        let drawn = started.elapsed().as_micros();
        let shown = c.end();
        #[cfg(feature = "test-hook")]
        paint_note(&format!("paint {drawn} {}", started.elapsed().as_micros()));
        (cx.animate, shown, news)
    };
    if shown {
        st.missed.set(0)
    } else {
        missed(hwnd, st)
    }
    wake(hwnd, st);
    // (told once the application is free again: what comes from Windows while a screen reader is called would be lost)
    if let Some(tell) = news {
        tell();
    }
    if animate {
        unsafe {
            // attend l'image suivante de l'écran : l'animation suit la fréquence d'affichage sans occuper le processeur
            let _ = DwmFlush();
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }
}

const RETRY_TIMER: usize = usize::MAX - 8;

/// This image did not reach the screen: another one is asked for, a little later (the graphics card is coming back),
/// for as long as it takes.
fn missed(hwnd: HWND, st: &State) {
    let n = st.missed.get().saturating_add(1);
    st.missed.set(n);
    unsafe {
        SetTimer(Some(hwnd), RETRY_TIMER, if n == 1 { 30 } else { 250 }, None);
    }
}

// ───────────────────────── the keyboard on the controls, tooltips ─────────────────────────

const TIP_TIMER: usize = usize::MAX - 7;

/// What the window draws over the app: the ring of the keyboard, the tooltip.
fn over_the_app(st: &State, c: &mut Canvas, cx: &PaintCx) {
    let find = |c: &Canvas, key: Option<u64>| {
        let floor = c.parts.floor;
        key.and_then(|k| c.parts.nodes.iter().skip(floor).find(|n| n.key == k).cloned())
    };
    if let (None, Some((key, true))) = (st.ring.get(), st.ring_was.get())
        && find(c, Some(key)).is_some()
    {
        st.ring.set(Some(key));
    }
    if st.ring.get().is_some() {
        // (in a list with its own keys, the ring follows its current row; two lists in one window: the one it is in)
        let place = |n: &super::parts::Node| n.clip.unwrap_or_default();
        let on = find(c, st.ring.get());
        if on.as_ref().is_none_or(|n| n.list == Some(false))
            && let Some(at) = on.as_ref().map(place).or(st.ring_list.get())
            && let Some(n) = c.parts.nodes.iter().skip(c.parts.floor).find(|n| n.list == Some(true) && place(n) == at)
        {
            st.ring.set(Some(n.key));
        }
        st.ring_list.set(find(c, st.ring.get()).filter(|n| n.list.is_some()).as_ref().map(place));
        match find(c, st.ring.get()) {
            Some(n) if cx.active || cfg!(feature = "test-hook") => c.focus_ring(&n),
            Some(_) => {}
            // (the control is gone: another page, a dialog closed; or a menu is over it)
            None => {
                let was = st.ring.take();
                st.ring_was.set(was.map(|k| (k, c.parts.nodes.iter().any(|n| n.key == k))));
            }
        }
    }
    if st.tip_shown.get() {
        match find(c, st.tip.get()) {
            Some(n) => c.tooltip(&n, cx.w, cx.h),
            None => st.tip_shown.set(false),
        }
    }
}

/// The pointer is at `p` (None: it left, or a key or button was pressed): the tooltip of what it is over comes after a
/// moment, at once when another one has just been read.
fn tip_under(hwnd: HWND, st: &State, p: Option<Pt>) {
    let key = p.and_then(|p| {
        let c = st.canvas.try_borrow().ok()?;
        let over = |n: &&super::parts::Node| n.rect.contains(p) && n.clip.is_none_or(|q| q.contains(p));
        let n = c.parts.nodes.iter().skip(c.parts.floor).rev().filter(|n| n.tip || n.focusable()).find(over)?;
        n.tip.then_some(n.key)
    });
    if key == st.tip.get() {
        return;
    }
    st.tip.set(key);
    let now = std::time::Instant::now();
    unsafe {
        let _ = KillTimer(Some(hwnd), TIP_TIMER);
        if st.tip_shown.replace(false) {
            st.tip_last.set(Some(now));
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        if key.is_some() {
            let soon = st.tip_last.get().is_some_and(|t| now - t < std::time::Duration::from_millis(400));
            SetTimer(Some(hwnd), TIP_TIMER, if soon { 80 } else { 550 }, None);
        }
    }
}

/// The controls of the last image, and the first one that counts (those before are behind a dialog).
fn controls(st: &State) -> (Vec<super::parts::Node>, usize) {
    st.canvas.try_borrow().map(|c| (c.parts.nodes.clone(), c.parts.floor)).unwrap_or_default()
}

/// Puts the ring on a control, and scrolls until it is seen.
fn ring_on(hwnd: HWND, st: &State, key: u64) {
    st.ring.set(Some(key));
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
    in_sight(hwnd, key);
}

/// Scrolls until a control is seen.
fn in_sight(hwnd: HWND, key: u64) {
    let mut before = f32::NAN;
    for _ in 0..60 {
        let Some(st) = state(hwnd) else { return };
        let (nodes, _) = controls(st);
        let Some((r, clip)) = nodes.iter().find(|n| n.key == key).and_then(|n| Some((n.rect, n.clip?))) else { return };
        let up = r.y < clip.y + 2.0;
        if (!up && r.bottom() <= clip.bottom() - 2.0) || r.y == before || r.h > clip.h {
            return;
        }
        before = r.y;
        let p = pt(clip.x + clip.w / 2.0, clip.y + clip.h / 2.0);
        dispatch(hwnd, st, Event::Wheel { p, dx: 0.0, dy: if up { 1.0 } else { -1.0 }, mods: Mods::default() });
        if let Some(st) = state(hwnd) {
            paint(hwnd, st);
        }
    }
}

/// Tab: the next control (the one before with Shift). False when the image has none.
fn tab(hwnd: HWND, st: &State, back: bool) -> bool {
    let (mut nodes, mut floor) = controls(st);
    if !nodes.iter().skip(floor).any(|n| n.focusable()) {
        // (the key has just brought them back: the controls over a film)
        paint(hwnd, st);
        (nodes, floor) = controls(st);
    }
    let from = st.ring.get().or_else(|| st.canvas.try_borrow().ok().and_then(|c| c.parts.here));
    // (the ring went by itself: it is back where it was)
    let was = st.ring_was.take().map(|w| w.0).filter(|k| from.is_none() && nodes.iter().skip(floor).any(|n| n.key == *k && n.focusable()));
    match was.or_else(|| super::parts::next_focus(&nodes, floor, from, back)) {
        Some(key) => {
            ring_on(hwnd, st, key);
            // (a text field opens at once: one types straight away; its own frame lights up, no ring is needed)
            if nodes.iter().any(|n| n.key == key && n.role == Role::Field) {
                press(hwnd, key);
                if let Some(st) = state(hwnd)
                    && st.edit().is_some_and(|e| e.visible())
                {
                    st.ring.set(None);
                }
            }
            true
        }
        None => false,
    }
}

/// Tab in a text field: the keyboard goes back to the window, on the control after the field (`px`: where it is).
fn leave_field(hwnd: HWND, st: &State, px: (u32, u32, u32, u32), back: bool) {
    let s = scale_of(hwnd);
    let p = pt((px.0 as f32 + px.2 as f32 / 2.0) / s, (px.1 as f32 + px.3 as f32 / 2.0) / s);
    let (nodes, _) = controls(st);
    st.ring.set(nodes.iter().rev().find(|n| n.focusable() && n.rect.contains(p)).map(|n| n.key));
    unsafe {
        let _ = SetFocus(Some(hwnd));
    }
    if let Some(st) = state(hwnd) {
        tab(hwnd, st, back);
    }
}

/// A key while the ring is shown: Enter and Space press its control, the arrows change a choice or a slider, the menu
/// key opens its menu. False: the key is for the app.
fn ring_key(hwnd: HWND, st: &State, vk: u16, m: Mods, repeat: bool) -> bool {
    let Some(key) = st.ring.get() else { return false };
    let (nodes, floor) = controls(st);
    let Some(mut n) = nodes.iter().skip(floor).find(|n| n.key == key).cloned() else { return false };
    let arrow = match VIRTUAL_KEY(vk) {
        VK_LEFT | VK_UP => Some(true),
        VK_RIGHT | VK_DOWN => Some(false),
        _ => None,
    };
    if m.ctrl || m.alt || (n.list.is_some() && vk != VK_ESCAPE.0) {
        return false;
    }
    if matches!(VIRTUAL_KEY(vk), VK_APPS | VK_F10) || (n.role == Role::Slider && arrow.is_some()) {
        match brought(hwnd, key) {
            Some(b) => n = b,
            None => return false,
        }
    }
    match (VIRTUAL_KEY(vk), n.role, arrow) {
        // (held down, it presses once: "Delete" would act on one thing after the other)
        (VK_RETURN | VK_SPACE, ..) if !m.shift && repeat => {}
        (VK_RETURN | VK_SPACE, ..) if !m.shift => press(hwnd, key),
        (_, Role::Choice, Some(back)) => {
            if let Some(k) = super::parts::next_choice(&nodes, key, back) {
                st.ring.set(Some(k));
                press(hwnd, k);
            }
        }
        (_, Role::Slider, Some(_)) => {
            let step = if m.shift { 0.1 } else { 0.02 };
            // (up and right: more, whichever way the slider goes)
            let more = matches!(VIRTUAL_KEY(vk), VK_UP | VK_RIGHT);
            let v = (n.part + if more { step } else { -step }).clamp(0.0, 1.0);
            let r = n.rect;
            let at = if r.h > r.w { pt(r.x + r.w / 2.0, r.bottom() - r.h * v) } else { pt(r.x + r.w * v, r.y + r.h / 2.0) };
            click(hwnd, at, Button::Left);
        }
        (VK_APPS, ..) => click(hwnd, n.at, Button::Right),
        (VK_F10, ..) if m.shift => click(hwnd, n.at, Button::Right),
        (VK_ESCAPE, ..) => {
            // (the ring goes away, and the app has the key: it may close a dialog)
            st.ring.set(None);
            st.ring_was.set(Some((key, false)));
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            return false;
        }
        _ => return false,
    }
    true
}

/// The control `key`, scrolled where it can be pressed (elsewhere, the press would be for what is drawn there: the
/// window's own buttons). None: it cannot be.
fn brought(hwnd: HWND, key: u64) -> Option<super::parts::Node> {
    let find = || {
        let (nodes, floor) = controls(state(hwnd)?);
        nodes.into_iter().skip(floor).find(|n| n.key == key && n.focusable())
    };
    let seen = |n: &super::parts::Node| n.clip.is_none_or(|c| c.contains(n.at));
    let n = find()?;
    if seen(&n) {
        return Some(n);
    }
    in_sight(hwnd, key);
    find().filter(seen)
}

/// Presses the control `key`, as a click in its middle would.
fn press(hwnd: HWND, key: u64) {
    if let Some(n) = brought(hwnd, key) {
        click(hwnd, n.at, Button::Left);
    }
}

/// A click at `p` without the mouse; then the pointer is said to be where it really is.
fn click(hwnd: HWND, p: Pt, button: Button) {
    let none = Mods::default();
    for ev in [Event::MouseMove { p, mods: none }, Event::MouseDown { p, button, clicks: 1, mods: none }, Event::MouseUp { p, button, mods: none }] {
        // (the state is looked up each time: the click may close the window)
        let Some(st) = state(hwnd) else { return };
        dispatch(hwnd, st, ev);
    }
    release(hwnd);
    let Some(st) = state(hwnd) else { return };
    let mut q = POINT::default();
    let mut rc = RECT::default();
    let inside = unsafe {
        let _ = GetCursorPos(&mut q);
        let _ = ScreenToClient(hwnd, &mut q);
        let _ = GetClientRect(hwnd, &mut rc);
        st.tracking.get() && q.x >= 0 && q.y >= 0 && q.x < rc.right && q.y < rc.bottom
    };
    let s = scale_of(hwnd);
    dispatch(hwnd, st, if inside { Event::MouseMove { p: pt(q.x as f32 / s, q.y as f32 / s), mods: none } } else { Event::MouseLeave });
}

/// Test builds only: one line per event of drawing in the file named by PLUME_PAINT_LOG ("paint <µs> <µs>" for each
/// image: begin to the end of the app's drawing, then to the end of `EndDraw`, where the graphics card's work is waited for; "ambient" when the soft background of the shared glass is made again). For measuring the cost.
#[cfg(feature = "test-hook")]
pub(crate) fn paint_note(line: &str) {
    use std::io::Write;
    static LOG: std::sync::OnceLock<Option<std::sync::Mutex<std::fs::File>>> = std::sync::OnceLock::new();
    let log = LOG.get_or_init(|| {
        let path = std::env::var_os("PLUME_PAINT_LOG")?;
        std::fs::OpenOptions::new().create(true).append(true).open(path).ok().map(std::sync::Mutex::new)
    });
    if let Some(f) = log
        && let Ok(mut f) = f.lock()
    {
        let _ = writeln!(f, "{line}");
    }
}

/// Where Windows keeps a window: maximized, or minimized from there (it is maximized again when it comes back).
fn maximized(wp: &WINDOWPLACEMENT) -> bool {
    wp.showCmd == SW_SHOWMAXIMIZED.0 as u32 || (wp.showCmd == SW_SHOWMINIMIZED.0 as u32 && wp.flags.contains(WPF_RESTORETOMAXIMIZED))
}

/// The client area of a maximized window: `r`, which Windows has already taken its left, right and bottom borders off.
/// The top goes back on the screen, `frame` pixels lower; and each edge of the screen where a taskbar hides (`bars`:
/// left, top, right, bottom) stays free on two pixels, or the pointer could never call that bar.
fn zoomed(r: RECT, frame: i32, bars: [bool; 4]) -> RECT {
    let free = bars.map(|b| if b { 2 } else { 0 });
    RECT { left: r.left + free[0], top: r.top + frame + free[1], right: r.right - free[2], bottom: r.bottom - free[3] }
}

/// The edges of the window's screen where a taskbar hides by itself: left, top, right, bottom.
fn hidden_bars(hwnd: HWND) -> [bool; 4] {
    use windows::Win32::{
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
        UI::Shell::{ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_GETAUTOHIDEBAREX, ABM_GETSTATE, ABS_AUTOHIDE, APPBARDATA, SHAppBarMessage},
    };
    let ask = |what, edge, rc| {
        let mut d = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, uEdge: edge, rc, ..Default::default() };
        unsafe { SHAppBarMessage(what, &mut d) }
    };
    // (a taskbar that no longer answers would keep this window waiting with it)
    if unsafe { FindWindowW(w!("Shell_TrayWnd"), None).is_ok_and(|bar| IsHungAppWindow(bar).as_bool()) } {
        return [false; 4];
    }
    if ask(ABM_GETSTATE, 0, RECT::default()) & ABS_AUTOHIDE as usize == 0 {
        return [false; 4];
    }
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    if !unsafe { GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi) }.as_bool() {
        return [false; 4];
    }
    [ABE_LEFT, ABE_TOP, ABE_RIGHT, ABE_BOTTOM].map(|edge| ask(ABM_GETAUTOHIDEBAREX, edge, mi.rcMonitor) != 0)
}

// Un nom de message mal importé deviendrait un motif attrape-tout : le compilateur doit le refuser.
#[deny(unreachable_patterns, unused_variables)]
unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(st) = state(hwnd) else { return unsafe { DefWindowProcW(hwnd, msg, wp, lp) } };
    let hook = st.hook.try_borrow().ok().and_then(|h| h.clone());
    if let Some(r) = hook.and_then(|h| h(msg, wp, lp)) {
        return r;
    }
    unsafe {
        match msg {
            // notification du champ de saisie : son texte a changé
            WM_COMMAND => {
                if let Some(e) = st.edit()
                    && lp.0 == e.hwnd.0 as isize
                    && ((wp.0 >> 16) & 0xffff) as u32 == EN_CHANGE
                    && !e.quiet.get()
                {
                    dispatch(hwnd, st, Event::EditChanged(e.text()));
                }
                LRESULT(0)
            }
            WM_CTLCOLOREDIT => match st.edit() {
                Some(e) if lp.0 == e.hwnd.0 as isize => e.colors(HDC(wp.0 as _)),
                _ => DefWindowProcW(hwnd, msg, wp, lp),
            },
            WM_APP_EDIT_KEY => {
                let m = mods_for(wp.0 as u16);
                let was = st.edit().filter(|_| wp.0 == VK_TAB.0 as usize && !m.ctrl).and_then(|e| e.rect_px());
                let handled = dispatch(hwnd, st, Event::EditKey { vk: wp.0 as u16, mods: m });
                // (Tab that the app did nothing with: the field is still there, at the same place)
                if !handled
                    && was.is_some()
                    && let Some(st) = state(hwnd)
                    && st.edit().and_then(|e| e.rect_px()) == was
                {
                    leave_field(hwnd, st, was.unwrap_or_default(), m.shift);
                }
                LRESULT(0)
            }
            WM_APP_EDIT_BLUR => {
                if let Some(e) = st.edit()
                    && e.visible()
                    && GetFocus() != e.hwnd
                {
                    dispatch(hwnd, st, Event::EditBlur);
                }
                LRESULT(0)
            }
            // La zone cliente couvre aussi l'ancienne barre de titre ; les bords gauche, droit et bas restent à Windows.
            WM_NCCALCSIZE if wp.0 != 0 => {
                let params = &mut *(lp.0 as *mut NCCALCSIZE_PARAMS);
                let top = params.rgrc[0].top;
                let r = DefWindowProcW(hwnd, msg, wp, lp);
                if r.0 != 0 {
                    return r;
                }
                params.rgrc[0].top = top;
                if IsZoomed(hwnd).as_bool() {
                    // agrandie, la fenêtre déborde de l'écran de l'épaisseur du cadre
                    let dpi = GetDpiForWindow(hwnd);
                    let frame = GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                    // (full screen, without its frame, it covers everything)
                    let bars = if GetWindowLongPtrW(hwnd, GWL_STYLE) & WS_THICKFRAME.0 as isize != 0 { hidden_bars(hwnd) } else { [false; 4] };
                    params.rgrc[0] = zoomed(params.rgrc[0], frame, bars);
                }
                LRESULT(0)
            }
            WM_NCHITTEST => {
                let r = DefWindowProcW(hwnd, msg, wp, lp);
                if r.0 != HTCLIENT as isize {
                    return r;
                }
                let p = screen_pt(hwnd, lp);
                let area = st.handler.try_borrow().map_or(Area::Client, |h| h.area(p));
                if !IsZoomed(hwnd).as_bool() && p.y < 5.0 && !matches!(area, Area::Control | Area::MaxButton) {
                    // bord haut : redimensionner
                    let w = st.canvas.try_borrow().map_or(f32::MAX, |c| c.size().0);
                    let corner = match (p.x < 10.0, p.x > w - 10.0) {
                        (true, _) => HTTOPLEFT,
                        (false, true) => HTTOPRIGHT,
                        (false, false) => HTTOP,
                    };
                    return LRESULT(corner as isize);
                }
                LRESULT(match area {
                    Area::Caption => HTCAPTION,
                    Area::MaxButton => HTMAXBUTTON,
                    _ => HTCLIENT,
                } as isize)
            }
            // Sur le bouton « agrandir », la souris arrive par les messages de la zone non cliente : on les traite
            // comme les autres, sans laisser Windows y dessiner son vieux bouton.
            WM_NCMOUSEMOVE if wp.0 == HTMAXBUTTON as usize => {
                if !st.tracking_nc.replace(true) {
                    let mut t =
                        TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE | TME_NONCLIENT, hwndTrack: hwnd, dwHoverTime: 0 };
                    let _ = TrackMouseEvent(&mut t);
                }
                dispatch(hwnd, st, Event::MouseMove { p: screen_pt(hwnd, lp), mods: mods() });
                LRESULT(0)
            }
            WM_NCMOUSELEAVE => {
                if st.tracking_nc.replace(false) {
                    dispatch(hwnd, st, Event::MouseLeave);
                }
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if wp.0 == HTMAXBUTTON as usize => {
                // la suite du geste (le relâchement) arrive ensuite comme pour n'importe quel bouton
                st.left.set(true);
                SetCapture(hwnd);
                dispatch(hwnd, st, Event::MouseDown { p: screen_pt(hwnd, lp), button: Button::Left, clicks: 1, mods: mods() });
                LRESULT(0)
            }
            WM_NCLBUTTONUP if wp.0 == HTMAXBUTTON as usize => {
                release(hwnd);
                dispatch(hwnd, st, Event::MouseUp { p: screen_pt(hwnd, lp), button: Button::Left, mods: mods() });
                LRESULT(0)
            }
            // pas de vieille barre de titre redessinée par Windows quand la fenêtre change d'état
            WM_NCACTIVATE => DefWindowProcW(hwnd, msg, wp, LPARAM(-1)),
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                paint(hwnd, st);
                LRESULT(0)
            }
            WM_SIZE => {
                st.shrunk.set(wp.0 as u32 == SIZE_MINIMIZED);
                if let Ok(mut c) = st.canvas.try_borrow_mut() {
                    c.resize();
                }
                dispatch(hwnd, st, Event::Resized);
                let _ = InvalidateRect(Some(hwnd), None, false);
                // pendant un redimensionnement, dessiner tout de suite : la fenêtre suit la souris sans bandes vides
                // (state looked up again: the window may have been closed during what the event opened)
                if wp.0 as u32 != SIZE_MINIMIZED
                    && let Some(st) = state(hwnd)
                    && !st.asleep.get()
                {
                    paint(hwnd, st);
                }
                LRESULT(0)
            }
            // (drawn before it is on the screen: it never appears empty)
            WM_SHOWWINDOW if wp.0 != 0 && st.asleep.replace(false) => {
                paint(hwnd, st);
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_DPICHANGED => {
                let rc = &*(lp.0 as *const RECT);
                if let Ok(mut c) = st.canvas.try_borrow_mut() {
                    c.set_dpi_f((wp.0 & 0xffff) as f32 * zoom());
                }
                let _ = SetWindowPos(hwnd, None, rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top, SWP_NOZORDER | SWP_NOACTIVATE);
                dispatch(hwnd, st, Event::Scale);
                let _ = InvalidateRect(Some(hwnd), None, false);
                LRESULT(0)
            }
            WM_GETMINMAXINFO => {
                let info = &mut *(lp.0 as *mut MINMAXINFO);
                let (x, y) = min_px(hwnd, st.min);
                info.ptMinTrackSize = POINT { x, y };
                LRESULT(0)
            }
            WM_ACTIVATE => {
                let on = (wp.0 & 0xffff) as u32 != WA_INACTIVE;
                st.active.set(on);
                dispatch(hwnd, st, Event::Active(on));
                let _ = InvalidateRect(Some(hwnd), None, false);
                // the text field that had the keyboard has it again (Windows gives it to the window)
                if on && field_back(hwnd) { LRESULT(0) } else { DefWindowProcW(hwnd, msg, wp, lp) }
            }
            WM_SETFOCUS if field_back(hwnd) => LRESULT(0),
            // another window has the mouse: a menu, a question of Windows, a drag and drop
            WM_CAPTURECHANGED => {
                if lp.0 != hwnd.0 as isize {
                    drag_lost(hwnd);
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                // (the button is up, and its release never came here)
                if st.left.get() && wp.0 & MK_LBUTTON == 0 {
                    drag_lost(hwnd);
                    release(hwnd);
                }
                let Some(st) = state(hwnd) else { return LRESULT(0) };
                if !st.tracking.replace(true) {
                    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                    let _ = TrackMouseEvent(&mut t);
                }
                dispatch(hwnd, st, Event::MouseMove { p: client_pt(hwnd, lp), mods: mods() });
                if let Some(st) = state(hwnd) {
                    tip_under(hwnd, st, Some(client_pt(hwnd, lp)));
                }
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                st.tracking.set(false);
                tip_under(hwnd, st, None);
                dispatch(hwnd, st, Event::MouseLeave);
                LRESULT(0)
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_RBUTTONDBLCLK | WM_MBUTTONDOWN | WM_MBUTTONDBLCLK | WM_XBUTTONDOWN | WM_XBUTTONDBLCLK => {
                let button = match msg {
                    WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => Button::Left,
                    WM_RBUTTONDOWN | WM_RBUTTONDBLCLK => Button::Right,
                    WM_MBUTTONDOWN | WM_MBUTTONDBLCLK => Button::Middle,
                    _ if (wp.0 >> 16) & 0xffff == 1 => Button::Back,
                    _ => Button::Forward,
                };
                let clicks = if matches!(msg, WM_LBUTTONDBLCLK | WM_RBUTTONDBLCLK | WM_MBUTTONDBLCLK | WM_XBUTTONDBLCLK) { 2 } else { 1 };
                // un clic dans la fenêtre reprend le clavier au champ de saisie (qui prévient alors l'application)
                // (first: the field must not take it back when the window gets it)
                if let Some(e) = st.edit() {
                    e.away.set(false);
                }
                if GetFocus() != hwnd {
                    let _ = SetFocus(Some(hwnd));
                }
                if button == Button::Left {
                    st.left.set(true);
                    SetCapture(hwnd);
                }
                // (the mouse takes over from the keyboard)
                st.ring.set(None);
                st.ring_was.set(None);
                tip_under(hwnd, st, None);
                dispatch(hwnd, st, Event::MouseDown { p: client_pt(hwnd, lp), button, clicks, mods: mods() });
                LRESULT(matches!(msg, WM_XBUTTONDOWN | WM_XBUTTONDBLCLK) as isize)
            }
            WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_XBUTTONUP => {
                let button = match msg {
                    WM_LBUTTONUP => Button::Left,
                    WM_RBUTTONUP => Button::Right,
                    WM_MBUTTONUP => Button::Middle,
                    _ if (wp.0 >> 16) & 0xffff == 1 => Button::Back,
                    _ => Button::Forward,
                };
                if button == Button::Left {
                    release(hwnd);
                }
                dispatch(hwnd, st, Event::MouseUp { p: client_pt(hwnd, lp), button, mods: mods() });
                LRESULT((msg == WM_XBUTTONUP) as isize)
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                let d = ((wp.0 >> 16) & 0xffff) as i16 as f32 / WHEEL_DELTA as f32;
                let (dx, dy) = if msg == WM_MOUSEHWHEEL { (d, 0.0) } else { (0.0, d) };
                tip_under(hwnd, st, None);
                dispatch(hwnd, st, Event::Wheel { p: screen_pt(hwnd, lp), dx, dy, mods: mods() });
                LRESULT(0)
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let (vk, m) = (wp.0 as u16, mods_for(wp.0 as u16));
                tip_under(hwnd, st, None);
                // the control the ring is on answers first; Tab, last: the app may have its own use for it
                let repeat = lp.0 & (1 << 30) != 0;
                let handled = ring_key(hwnd, st, vk, m, repeat)
                    || dispatch(hwnd, st, Event::Key { vk, mods: m, repeat })
                    || (vk == VK_TAB.0 && !m.ctrl && !m.alt && state(hwnd).is_some_and(|st| tab(hwnd, st, m.shift)));
                if handled {
                    // (state looked up again: the window may have been closed during a dialog the key opened)
                    if let Some(st) = state(hwnd) {
                        st.mute_syschar.set(msg == WM_SYSKEYDOWN);
                    }
                    LRESULT(0)
                } else {
                    DefWindowProcW(hwnd, msg, wp, lp)
                }
            }
            WM_SYSCHAR if st.mute_syschar.replace(false) => LRESULT(0),
            WM_CHAR => {
                let u = wp.0 as u16;
                if (0xD800..0xDC00).contains(&u) {
                    st.high.set(u);
                } else {
                    let hi = st.high.replace(0);
                    let ch = if (0xDC00..0xE000).contains(&u) && hi != 0 {
                        char::from_u32(0x10000 + (((hi as u32) - 0xD800) << 10) + (u as u32 - 0xDC00))
                    } else {
                        char::from_u32(u as u32)
                    };
                    if let Some(ch) = ch.filter(|c| !c.is_control()) {
                        dispatch(hwnd, st, Event::Char(ch));
                    }
                }
                LRESULT(0)
            }
            WM_SETCURSOR if (lp.0 & 0xffff) as u32 == HTCLIENT => {
                let mut p = POINT::default();
                let _ = GetCursorPos(&mut p);
                let _ = ScreenToClient(hwnd, &mut p);
                let s = scale_of(hwnd);
                let cur = st.handler.try_borrow().map_or(Cursor::Arrow, |h| h.cursor(pt(p.x as f32 / s, p.y as f32 / s)));
                let id = match cur {
                    Cursor::Arrow => IDC_ARROW,
                    Cursor::Hand => IDC_HAND,
                    Cursor::SizeWE => IDC_SIZEWE,
                    Cursor::SizeNS => IDC_SIZENS,
                    Cursor::Text => IDC_IBEAM,
                    Cursor::Cross => IDC_CROSS,
                    Cursor::SizeAll => IDC_SIZEALL,
                    Cursor::SizeNWSE => IDC_SIZENWSE,
                    Cursor::SizeNESW => IDC_SIZENESW,
                };
                if let Ok(h) = LoadCursorW(None, id) {
                    SetCursor(Some(h));
                }
                LRESULT(1)
            }
            WM_TIMER if wp.0 == TIP_TIMER => {
                let _ = KillTimer(Some(hwnd), TIP_TIMER);
                st.tip_shown.set(st.tip.get().is_some());
                let _ = InvalidateRect(Some(hwnd), None, false);
                LRESULT(0)
            }
            WM_TIMER if wp.0 == RETRY_TIMER => {
                let _ = KillTimer(Some(hwnd), RETRY_TIMER);
                let _ = InvalidateRect(Some(hwnd), None, false);
                LRESULT(0)
            }
            WM_GETOBJECT => match access::object(hwnd, wp, lp, || paint(hwnd, st)) {
                Some(r) => r,
                None => DefWindowProcW(hwnd, msg, wp, lp),
            },
            access::WM_PRESS => {
                press(hwnd, wp.0 as u64);
                LRESULT(0)
            }
            access::WM_FOCUS => {
                ring_on(hwnd, st, wp.0 as u64);
                LRESULT(0)
            }
            WM_TIMER => {
                dispatch(hwnd, st, Event::Timer(wp.0));
                LRESULT(0)
            }
            WM_SETTINGCHANGE => {
                if let Ok(mut c) = st.canvas.try_borrow_mut() {
                    c.parts.motion = super::parts::motion_wanted();
                }
                dispatch(hwnd, st, Event::SystemTheme);
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_COPYDATA => {
                let data = &*(lp.0 as *const windows::Win32::System::DataExchange::COPYDATASTRUCT);
                if data.dwData != COPY_TEXT || data.cbData > 1 << 20 {
                    return LRESULT(0);
                }
                // (closing, or about to: the other copy asks again, then opens its own window, or has this one once it is hidden)
                let mut close = MSG::default();
                if st.closing.get() || PeekMessageW(&mut close, Some(hwnd), WM_CLOSE, WM_CLOSE, PM_NOREMOVE | PM_QS_POSTMESSAGE).as_bool() {
                    return LRESULT(0);
                }
                // (state looked up again: looking at the queue lets through what other programs send)
                let Some(st) = state(hwnd) else { return LRESULT(0) };
                let _ = SetPropW(hwnd, TOOK_PROP, Some(HANDLE(wp.0 as _)));
                let bytes = if data.lpData.is_null() { &[][..] } else { std::slice::from_raw_parts(data.lpData as *const u8, data.cbData as usize) };
                let text = String::from_utf8_lossy(bytes).into_owned();
                if st.handler.try_borrow_mut().is_ok() {
                    dispatch(hwnd, st, Event::Opened(text));
                } else {
                    // (it came in the middle of an image, or of a dialog: the application takes it right after)
                    st.waiting.borrow_mut().push_back(Box::new(move |h, cx| h.event(Event::Opened(text), cx)));
                }
                LRESULT(1)
            }
            // DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE : clé USB, disque externe, lecteur réseau
            WM_DEVICECHANGE if matches!(wp.0, 0x8000 | 0x8004) => {
                dispatch(hwnd, st, Event::Devices);
                LRESULT(1)
            }
            // a task (or, without one, `wake`): it joins the waiting ones, which run now if the application is free;
            // otherwise they wait for it, without the message being posted again (that would keep the thread busy)
            WM_APP_TASK => {
                if lp.0 != 0 {
                    st.waiting.borrow_mut().push_back(*Box::from_raw(lp.0 as *mut Task));
                }
                run_waiting(hwnd);
                LRESULT(0)
            }
            // (WM_QUERYENDSESSION, just before, is answered "yes" by Windows itself: an app that must ask first, for a
            // document that cannot be kept otherwise, answers it in its hook)
            WM_ENDSESSION => {
                if wp.0 != 0 {
                    dispatch(hwnd, st, Event::EndSession);
                }
                LRESULT(0)
            }
            m if m == taskbar_created() => {
                dispatch(hwnd, st, Event::TaskbarCreated);
                LRESULT(0)
            }
            WM_CLOSE => {
                st.left.set(false);
                st.closing.set(true);
                dispatch(hwnd, st, Event::Close);
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_NCDESTROY => {
                access::forget(hwnd);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                // tasks still waiting for the application: freed with the window they were for, even if its state stays
                let waiting = st.waiting.try_borrow_mut().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
                drop(waiting);
                // l'état n'est libéré que si personne ne s'en sert (sinon tant pis pour quelques octets)
                if st.handler.try_borrow_mut().is_ok() && st.canvas.try_borrow_mut().is_ok() {
                    // (tests: kept aside instead, to check that nothing touches it once the window is gone)
                    #[cfg(test)]
                    tests::FREED.with(|f| f.borrow_mut().push(st as *const State as usize));
                    #[cfg(not(test))]
                    drop(Box::from_raw(st as *const State as *mut State));
                }
                if WINDOWS.with(|n| {
                    n.set(n.get().saturating_sub(1));
                    n.get()
                }) == 0
                {
                    PostQuitMessage(0);
                }
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

/// The message Explorer sends to every window when it makes the taskbar (if Windows gave no number, one that is never sent).
fn taskbar_created() -> u32 {
    static ID: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *ID.get_or_init(|| match unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) } {
        0 => u32::MAX,
        id => id,
    })
}

/// Position d'une fenêtre : rectangle restauré (coordonnées de l'espace de travail, en pixels) et état agrandi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub maximized: bool,
}

pub struct Options {
    pub title: String,
    /// Taille et taille minimale de la fenêtre, en DIP.
    pub size: (f32, f32),
    pub min: (f32, f32),
    pub dark: bool,
    /// Fond affiché avant la première image.
    pub background: Color,
    /// Faux : la fenêtre s'affiche sans prendre le focus (essais automatiques).
    pub activate: bool,
    /// Position retrouvée de la dernière fois.
    pub placement: Option<Placement>,
}

/// Crée une fenêtre. `make` construit l'application, qui reçoit la poignée de sa fenêtre.
pub fn create(gfx: &Rc<Gfx>, o: Options, make: impl FnOnce(Window) -> Box<dyn Handler>) -> Result<Window> {
    create_as(gfx, o, true, make)
}

/// The same window, neither shown nor drawn: for an app that starts near the clock. What draws (the graphics card's
/// driver takes some 30 MB) is only loaded once the window is shown.
pub fn create_hidden(gfx: &Rc<Gfx>, o: Options, make: impl FnOnce(Window) -> Box<dyn Handler>) -> Result<Window> {
    create_as(gfx, o, false, make)
}

fn create_as(gfx: &Rc<Gfx>, o: Options, shown: bool, make: impl FnOnce(Window) -> Box<dyn Handler>) -> Result<Window> {
    // WS_CLIPCHILDREN : le dessin de la fenêtre ne passe pas sur le champ de saisie
    let place = (CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT);
    let win = make_window(gfx, &o.title, (WINDOW_EX_STYLE(0), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN), place, o.min, o.background, make)?;
    let hwnd = win.hwnd;
    if let Some(st) = state(hwnd) {
        st.asleep.set(!shown);
    }
    unsafe {
        win.set_dark(o.dark);
        // taille demandée (jamais plus grande que l'écran, même agrandie par la taille choisie), et cadre recalculé
        // maintenant que la fenêtre a son état
        let s = scale_of(hwnd);
        let (mut w, mut h) = ((o.size.0 * s) as i32, (o.size.1 * s) as i32);
        let mut flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED;
        let (mut x, mut y) = (0, 0);
        if let Some(a) = work_area(hwnd) {
            let (aw, ah) = (a.right - a.left, a.bottom - a.top);
            if w > aw - 32 || h > ah - 32 {
                // trop grande pour l'écran : elle le remplit presque, au milieu
                (w, h) = (w.min(aw - 32).max(200), h.min(ah - 32).max(150));
                (x, y) = (a.left + (aw - w) / 2, a.top + (ah - h) / 2);
                flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED;
            }
        }
        let _ = SetWindowPos(hwnd, None, x, y, w, h, flags);
        let mut show = if o.activate { SW_SHOWNORMAL } else { SW_SHOWNOACTIVATE };
        if let Some(p) = o.placement.filter(|p| p.w >= 300 && p.h >= 200) {
            // Windows ramène de lui-même à l'écran une fenêtre dont le moniteur a disparu
            let wp = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                showCmd: SW_HIDE.0 as u32,
                rcNormalPosition: RECT { left: p.x, top: p.y, right: p.x + p.w, bottom: p.y + p.h },
                ..Default::default()
            };
            // (twice: on a screen of another scale than the one it was made on, the first makes the window follow that
            // scale, and changes the size asked for)
            let _ = SetWindowPlacement(hwnd, &wp);
            let _ = SetWindowPlacement(hwnd, &wp);
            if p.maximized && o.activate {
                show = SW_SHOWMAXIMIZED;
            }
        }
        if shown {
            let _ = ShowWindow(hwnd, show);
            let _ = UpdateWindow(hwnd);
        }
        Ok(win)
    }
}

/// A window without a frame that belongs over the others: a panel, a preview, a picture kept on the screen.
pub struct Popup {
    pub title: String,
    /// Where it goes, in pixels of the desktop: (x, y, width, height). Its scale is that of the screen it is on.
    pub at: (i32, i32, i32, i32),
    pub topmost: bool,
    /// False: showing it or clicking in it leaves the keyboard to the window that has it.
    pub activate: bool,
    pub dark: bool,
    pub background: Color,
    /// Rounded corners of Windows 11 (not for what covers a whole screen).
    pub round: bool,
}

/// Creates a [`Popup`], hidden: the app shows it (ShowWindow, SetWindowPos) once it has something to show. It is not in
/// the taskbar, and Windows does not animate it.
pub fn create_popup(gfx: &Rc<Gfx>, o: Popup, make: impl FnOnce(Window) -> Box<dyn Handler>) -> Result<Window> {
    let mut ex = WS_EX_TOOLWINDOW;
    if o.topmost {
        ex |= WS_EX_TOPMOST;
    }
    if !o.activate {
        ex |= WS_EX_NOACTIVATE;
    }
    let win = make_window(gfx, &o.title, (ex, WS_POPUP | WS_CLIPCHILDREN), o.at, (1.0, 1.0), o.background, make)?;
    unsafe {
        // (2: rounded, 1: square)
        let corners: i32 = if o.round { 2 } else { 1 };
        let _ = DwmSetWindowAttribute(win.hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corners as *const i32 as _, 4);
        let off: i32 = 1;
        let _ = DwmSetWindowAttribute(win.hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, &off as *const i32 as _, 4);
    }
    win.set_dark(o.dark);
    Ok(win)
}

/// The window itself, hidden, with its state.
fn make_window(
    gfx: &Rc<Gfx>,
    title: &str,
    (ex, style): (WINDOW_EX_STYLE, WINDOW_STYLE),
    (x, y, w, h): (i32, i32, i32, i32),
    min: (f32, f32),
    background: Color,
    make: impl FnOnce(Window) -> Box<dyn Handler>,
) -> Result<Window> {
    unsafe {
        let instance = GetModuleHandleW(None)?;
        thread_local! { static CLASS: Cell<bool> = const { Cell::new(false) }; }
        if !CLASS.with(|c| c.replace(true)) {
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_DBLCLKS,
                lpfnWndProc: Some(wndproc),
                hInstance: instance.into(),
                hIcon: LoadIconW(Some(instance.into()), windows::core::PCWSTR(1 as _)).unwrap_or_default(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                hbrBackground: CreateSolidBrush(windows::Win32::Foundation::COLORREF(background.colorref())),
                lpszClassName: w!("PlumeWindow"),
                ..Default::default()
            };
            RegisterClassExW(&class);
        }
        let title: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
        let hwnd = CreateWindowExW(ex, w!("PlumeWindow"), windows::core::PCWSTR(title.as_ptr()), style, x, y, w, h, None, None, Some(instance.into()), None)?;
        let win = Window { hwnd };
        let dpi = GetDpiForWindow(hwnd);
        let st = Box::new(State {
            handler: RefCell::new(make(win)),
            canvas: RefCell::new({
                let mut c = Canvas::new(gfx.clone(), hwnd, dpi);
                c.set_dpi_f(dpi as f32 * zoom());
                c
            }),
            min,
            tracking: Cell::new(false),
            tracking_nc: Cell::new(false),
            active: Cell::new(false),
            high: Cell::new(0),
            mute_syschar: Cell::new(false),
            edit: OnceCell::new(),
            edit_multi: OnceCell::new(),
            multi: Cell::new(false),
            font: gfx.edit_font,
            hook: RefCell::new(None),
            waiting: RefCell::new(Default::default()),
            ring: Cell::new(None),
            ring_was: Cell::new(None),
            ring_list: Cell::new(None),
            tip: Cell::new(None),
            tip_shown: Cell::new(false),
            tip_last: Cell::new(None),
            missed: Cell::new(0),
            asleep: Cell::new(false),
            left: Cell::new(false),
            shrunk: Cell::new(false),
            closing: Cell::new(false),
        });
        // (a program run as administrator hears it too)
        let _ = ChangeWindowMessageFilterEx(hwnd, taskbar_created(), MSGFLT_ALLOW, None);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(st) as isize);
        WINDOWS.with(|n| n.set(n.get() + 1));
        Ok(win)
    }
}

/// La fenêtre (de n'importe quel processus) marquée de ce nom par [`Window::mark`].
pub fn find(id: &str) -> Option<Window> {
    struct Search {
        name: Vec<u16>,
        found: Option<HWND>,
    }
    unsafe extern "system" fn each(hwnd: HWND, lp: LPARAM) -> windows::core::BOOL {
        unsafe {
            let search = &mut *(lp.0 as *mut Search);
            if !GetPropW(hwnd, windows::core::PCWSTR(search.name.as_ptr())).is_invalid() && ours(hwnd) {
                search.found = Some(hwnd);
                return false.into();
            }
            true.into()
        }
    }
    let mut search = Search { name: id.encode_utf16().chain(Some(0)).collect(), found: None };
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut search as *mut Search as isize));
    }
    search.found.map(|hwnd| Window { hwnd })
}

/// A window of the kit in a program of this program's folder: another program's window carrying the same mark is
/// not a Plume app (it would receive the command line). The folder, not the file: after an update, the program still
/// running was renamed (*.old) next to the new one.
fn ours(hwnd: HWND) -> bool {
    use windows::Win32::{
        Foundation::CloseHandle,
        System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
    };
    let mut class = [0u16; 16];
    let n = unsafe { GetClassNameW(hwnd, &mut class) } as usize;
    if String::from_utf16_lossy(&class[..n.min(class.len())]) != "PlumeWindow" {
        return false;
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    let Ok(process) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else { return false };
    let mut buf = vec![0u16; 32_768];
    let mut len = buf.len() as u32;
    let named = unsafe { QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut len) }.is_ok();
    unsafe {
        let _ = CloseHandle(process);
    }
    let theirs = std::path::PathBuf::from(String::from_utf16_lossy(&buf[..len as usize]));
    named && std::env::current_exe().is_ok_and(|mine| same_folder(&theirs, &mine))
}

/// The folder of a program, written the same way whatever the letter case and the form of the path.
pub(crate) fn folder_key(program: &std::path::Path) -> Option<String> {
    program.parent().map(|d| std::fs::canonicalize(d).unwrap_or_else(|_| d.to_path_buf()).to_string_lossy().to_lowercase())
}

/// Two programs in the same folder (letter case and the form of the path aside).
fn same_folder(a: &std::path::Path, b: &std::path::Path) -> bool {
    let a = folder_key(a);
    a.as_ref().is_some_and(|a| !a.is_empty()) && a == folder_key(b)
}

/// Boucle de messages : rend la main quand la dernière fenêtre est fermée.
pub fn run() {
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Real windows of the kit, never shown, driven with the messages Windows would send. Nothing may panic inside the
/// window procedure (that would abort the tests): what the handlers see is recorded and checked afterwards.
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::{
        sync::{
            Arc, Mutex,
            atomic::{AtomicUsize, Ordering},
        },
        time::{Duration, Instant},
    };

    thread_local! {
        /// The states of the windows destroyed on this thread: kept (not freed) by WM_NCDESTROY in tests.
        pub(crate) static FREED: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
        /// Timer messages handed out by `pump`.
        static TIMERS: Cell<usize> = const { Cell::new(0) };
        /// Drags the windows of this thread were told are lost.
        static LOST: Cell<usize> = const { Cell::new(0) };
        /// Fields the windows of this thread were told have the keyboard again.
        static BACK: Cell<usize> = const { Cell::new(0) };
        /// Images asked of the applications of this thread.
        static IMAGES: Cell<usize> = const { Cell::new(0) };
    }

    type On = Box<dyn FnMut(&Event, &mut Cx)>;

    /// An application that does what the test asks on each event, and counts its images.
    struct Probe {
        on: On,
        closed: Rc<Cell<bool>>,
        /// Images asked of the application after its window received `Close`.
        late_paints: Rc<Cell<usize>>,
    }

    impl Handler for Probe {
        fn paint(&mut self, _c: &mut Canvas, _cx: &mut PaintCx) {
            IMAGES.with(|n| n.set(n.get() + 1));
            if self.closed.get() {
                self.late_paints.set(self.late_paints.get() + 1);
            }
        }
        fn event(&mut self, ev: Event, cx: &mut Cx) {
            if matches!(ev, Event::Close) {
                self.closed.set(true);
            }
            (self.on)(&ev, cx);
        }
        fn drag_lost(&mut self, _cx: &mut Cx) {
            LOST.with(|l| l.set(l.get() + 1));
        }
        fn field_back(&mut self, _cx: &mut Cx) {
            BACK.with(|b| b.set(b.get() + 1));
        }
        fn area(&self, _p: Pt) -> Area {
            Area::Client
        }
        fn as_any(&mut self) -> &mut dyn Any {
            self
        }
    }

    /// A window of the kit that is never shown: the class, procedure and state of `create`.
    fn hidden(on: impl FnMut(&Event, &mut Cx) + 'static) -> (HWND, Rc<Cell<usize>>) {
        let late_paints = Rc::new(Cell::new(0));
        let probe = Probe { on: Box::new(on), closed: Rc::new(Cell::new(false)), late_paints: late_paints.clone() };
        unsafe {
            let instance = GetModuleHandleW(None).unwrap();
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_DBLCLKS,
                lpfnWndProc: Some(wndproc),
                hInstance: instance.into(),
                lpszClassName: w!("PlumeWindow"),
                ..Default::default()
            };
            // (another test may have registered it already: the same class)
            RegisterClassExW(&class);
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("PlumeWindow"),
                w!("test"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                400,
                300,
                None,
                None,
                Some(instance.into()),
                None,
            )
            .unwrap();
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
            let gfx = Rc::new(Gfx::new().unwrap());
            let st = Box::new(State {
                handler: RefCell::new(Box::new(probe)),
                canvas: RefCell::new(Canvas::new(gfx.clone(), hwnd, 96)),
                min: (100.0, 100.0),
                tracking: Cell::new(false),
                tracking_nc: Cell::new(false),
                active: Cell::new(false),
                high: Cell::new(0),
                mute_syschar: Cell::new(false),
                edit: OnceCell::new(),
                edit_multi: OnceCell::new(),
                multi: Cell::new(false),
                font: gfx.edit_font,
                hook: RefCell::new(None),
                waiting: RefCell::new(Default::default()),
                ring: Cell::new(None),
                ring_was: Cell::new(None),
                ring_list: Cell::new(None),
                tip: Cell::new(None),
                tip_shown: Cell::new(false),
                tip_last: Cell::new(None),
                missed: Cell::new(0),
                asleep: Cell::new(false),
                left: Cell::new(false),
                shrunk: Cell::new(false),
                closing: Cell::new(false),
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(st) as isize);
            WINDOWS.with(|n| n.set(n.get() + 1));
            (hwnd, late_paints)
        }
    }

    pub(crate) fn unseen(on: impl FnMut(&Event, &mut Cx) + 'static) -> HWND {
        hidden(on).0
    }

    /// A message loop like a Windows dialog's, for at most `ms` or until `stop`. Returns how many task messages it
    /// handed to the window.
    pub(crate) fn pump(ms: u64, mut stop: impl FnMut() -> bool) -> usize {
        let end = Instant::now() + Duration::from_millis(ms);
        let mut tasks = 0;
        let mut msg = MSG::default();
        while Instant::now() < end && !stop() {
            unsafe {
                if PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_APP_TASK {
                        tasks += 1;
                    }
                    if msg.message == WM_TIMER {
                        TIMERS.with(|t| t.set(t.get() + 1));
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                } else {
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
        }
        tasks
    }

    pub(crate) fn gone(hwnd: HWND) -> bool {
        unsafe { !IsWindow(Some(hwnd)).as_bool() }
    }

    /// Finding 1: a task sent while the application is busy in a dialog of its own (its message loop runs inside the
    /// event) waits without the thread spinning, then runs soon after, in order.
    #[test]
    fn a_busy_application_does_not_make_the_thread_spin() {
        let ran = Arc::new(Mutex::new(Vec::<u32>::new()));
        let seen = Rc::new(Cell::new(usize::MAX));
        let ran_during = Rc::new(Cell::new(usize::MAX));
        let timers = Rc::new(Cell::new(0));
        let (r, s, d, t) = (ran.clone(), seen.clone(), ran_during.clone(), timers.clone());
        let (hwnd, _) = hidden(move |ev, cx| {
            if let Event::Timer(1) = ev {
                for i in 0..3 {
                    let r = r.clone();
                    cx.sender().send(move |_, _| r.lock().unwrap().push(i));
                }
                // the dialog: one second of its message loop (with a timer of 10 ms, as a dialog may have)
                let before = TIMERS.with(Cell::get);
                s.set(pump(1000, || false));
                t.set(TIMERS.with(Cell::get) - before);
                d.set(r.lock().unwrap().len());
            }
        });
        unsafe {
            SetTimer(Some(hwnd), 7, 10, None);
            SendMessageW(hwnd, WM_TIMER, Some(WPARAM(1)), Some(LPARAM(0)));
            let _ = KillTimer(Some(hwnd), 7);
        }
        // the dialog is closed: the tasks run at the next turn of the loop
        pump(500, || ran.lock().unwrap().len() == 3);
        let later = ran.clone();
        assert!(Window { hwnd }.sender().send(move |_, _| later.lock().unwrap().push(3)));
        pump(500, || ran.lock().unwrap().len() == 4);
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        assert!(seen.get() <= 3, "{} task messages handled in one second of the dialog", seen.get());
        // (Windows makes timer messages, like input, only when no posted message waits: a message posted again at
        // once starves them)
        assert!(timers.get() >= 10, "{} timer messages in one second of the dialog", timers.get());
        assert_eq!(ran_during.get(), 0, "no task runs while the application is busy");
        assert_eq!(*ran.lock().unwrap(), vec![0, 1, 2, 3], "every task, in order");
    }

    /// Finding 1: a task still waiting when the window goes is freed (not run: its window is gone).
    #[test]
    fn a_waiting_task_is_freed_with_its_window() {
        struct Guard(Arc<AtomicUsize>);
        impl Drop for Guard {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
        let dropped = Arc::new(AtomicUsize::new(0));
        let ran = Arc::new(AtomicUsize::new(0));
        let (dr, rn) = (dropped.clone(), ran.clone());
        let (hwnd, _) = hidden(move |ev, cx| {
            if let Event::Timer(1) = ev {
                let (guard, rn) = (Guard(dr.clone()), rn.clone());
                cx.sender().send(move |_, _| {
                    let _keep = &guard;
                    rn.fetch_add(1, Ordering::SeqCst);
                });
                // a dialog: the task arrives while the application is busy, then the window is closed
                pump(100, || false);
                cx.window.close();
                let hwnd = cx.window.hwnd;
                pump(1000, || gone(hwnd));
            }
        });
        unsafe { SendMessageW(hwnd, WM_TIMER, Some(WPARAM(1)), Some(LPARAM(0))) };
        pump(200, || false);
        assert!(gone(hwnd));
        assert_eq!(ran.load(Ordering::SeqCst), 0, "the window was gone before the application was free");
        assert_eq!(dropped.load(Ordering::SeqCst), 1, "the task was freed");
    }

    /// What a second launch hands over (a file, an order) while the application is busy is not lost: it takes it right after.
    #[test]
    fn a_text_handed_over_to_a_busy_application_waits_for_it() {
        let got = Rc::new(RefCell::new(Vec::new()));
        let g = got.clone();
        let (hwnd, _) = hidden(move |ev, cx| match ev {
            Event::Timer(1) => {
                assert!(cx.window.send_text("busy"));
                g.borrow_mut().push("end of the event".to_string());
            }
            Event::Opened(text) => g.borrow_mut().push(text.clone()),
            _ => {}
        });
        Window { hwnd }.send_text("free");
        unsafe { SendMessageW(hwnd, WM_TIMER, Some(WPARAM(1)), Some(LPARAM(0))) };
        pump(1000, || got.borrow().len() == 3);
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        assert_eq!(*got.borrow(), ["free", "end of the event", "busy"]);
    }

    /// Finding 2: a key that opens a dialog (after the event) during which the window is closed: nothing is written
    /// into the window's state once it is gone.
    #[test]
    fn a_key_whose_dialog_outlives_the_window_writes_nothing_after() {
        let (hwnd, _) = hidden(|ev, cx| {
            if let Event::Key { vk: 0x4F, .. } = ev {
                cx.handled();
                cx.after(|w| {
                    // the dialog's loop; the window is closed meanwhile (an update restarting the app)
                    w.close();
                    let hwnd = w.hwnd;
                    pump(1000, || gone(hwnd));
                });
            }
        });
        let st = state(hwnd).unwrap() as *const State as usize;
        // Alt+O: a handled WM_SYSKEYDOWN sets `mute_syschar`
        unsafe { SendMessageW(hwnd, WM_SYSKEYDOWN, Some(WPARAM(0x4F)), Some(LPARAM(0))) };
        assert!(gone(hwnd));
        assert!(FREED.with(|f| f.borrow().contains(&st)), "the state was released");
        let written = unsafe { (*(st as *const State)).mute_syschar.get() };
        assert!(!written, "written into the state of a destroyed window");
    }

    /// Finding 2, the same for a resize whose event opens something during which the window is closed: no image is
    /// asked of the application once its window is gone.
    #[test]
    fn a_resize_whose_dialog_outlives_the_window_paints_nothing_after() {
        let armed = Rc::new(Cell::new(false));
        let a = armed.clone();
        let (hwnd, late_paints) = hidden(move |ev, cx| {
            if matches!(ev, Event::Resized) && a.get() {
                cx.after(|w| {
                    w.close();
                    let hwnd = w.hwnd;
                    pump(1000, || gone(hwnd));
                });
            }
        });
        let size = LPARAM((300 << 16) | 400);
        unsafe { SendMessageW(hwnd, WM_SIZE, Some(WPARAM(SIZE_RESTORED as usize)), Some(size)) };
        armed.set(true);
        unsafe { SendMessageW(hwnd, WM_SIZE, Some(WPARAM(SIZE_RESTORED as usize)), Some(size)) };
        assert!(gone(hwnd));
        assert_eq!(late_paints.get(), 0, "painted after the window was destroyed");
    }

    /// Sets the keys this thread believes are held (what `GetKeyState` answers), for the time of `f`.
    fn holding<R>(keys: &[VIRTUAL_KEY], f: impl FnOnce() -> R) -> R {
        use windows::Win32::UI::Input::KeyboardAndMouse::SetKeyboardState;
        let mut all = [0u8; 256];
        for k in keys {
            all[k.0 as usize] = 0x80;
        }
        unsafe {
            let _ = SetKeyboardState(&all);
        }
        let r = f();
        unsafe {
            let _ = SetKeyboardState(&[0u8; 256]);
        }
        r
    }
    const ALTGR: [VIRTUAL_KEY; 4] = [VK_CONTROL, VK_LCONTROL, VK_MENU, VK_RMENU];

    fn field(hwnd: HWND, text: &str, multiline: bool) -> HWND {
        let white = Color::hex(0xffffff);
        let style = EditStyle { fg: Color::hex(0), bg: white, size: 13.0, select: None, placeholder: String::new(), password: false, multiline };
        Window { hwnd }.edit_show(crate::rect(0.0, 0.0, 200.0, 100.0), text, &style);
        state(hwnd).unwrap().edit().unwrap().hwnd
    }

    /// AltGr+A is how "ą" is typed on a Polish keyboard: it is not Ctrl+A, which selects everything.
    #[test]
    fn altgr_types_and_is_no_shortcut() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let s = seen.clone();
        let (hwnd, _) = hidden(move |ev, _| {
            if let Event::Key { mods, .. } = ev {
                s.borrow_mut().push(*mods);
            }
        });
        let e = field(hwnd, "zaj", false);
        holding(&ALTGR, || unsafe {
            SendMessageW(e, WM_KEYDOWN, Some(WPARAM(0x41)), Some(LPARAM(1)));
            SendMessageW(e, WM_CHAR, Some(WPARAM(0x105)), Some(LPARAM(1)));
            SendMessageW(hwnd, WM_KEYDOWN, Some(WPARAM(0x41)), Some(LPARAM(1)));
        });
        let typed = state(hwnd).unwrap().edit().unwrap().text();
        // the real Ctrl+A still selects everything
        holding(&[VK_CONTROL, VK_LCONTROL], || unsafe {
            SendMessageW(e, WM_KEYDOWN, Some(WPARAM(0x41)), Some(LPARAM(1)));
            SendMessageW(hwnd, WM_KEYDOWN, Some(WPARAM(0x41)), Some(LPARAM(1)));
        });
        unsafe { SendMessageW(e, WM_CHAR, Some(WPARAM(0x78)), Some(LPARAM(1))) };
        let replaced = state(hwnd).unwrap().edit().unwrap().text();
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        assert_eq!(typed, "zają");
        assert_eq!(replaced, "x");
        assert_eq!(*seen.borrow(), [Mods { alt: true, ..Default::default() }, Mods { ctrl: true, ..Default::default() }]);
    }

    /// What AltGr writes is asked of the keyboards installed on this PC (none is added for the test).
    #[test]
    fn what_altgr_writes() {
        let mut all = [HKL::default(); 32];
        let n = unsafe { GetKeyboardLayoutList(Some(&mut all)) } as usize;
        for l in &all[..n] {
            match (l.0 as usize >> 16) & 0xffff {
                // US: no AltGr; French: # { [ | on the digits; Polish (programmers)
                0x0409 => assert_eq!(writes(0x41, false, *l), None),
                0x040c => assert_eq!((writes(0x33, false, *l), writes(0x41, false, *l)), (Some('#'), None)),
                0x0415 => assert_eq!(writes(0x41, false, *l), Some('ą')),
                _ => {}
            }
        }
        // a function key writes nothing anywhere
        assert_eq!(altgr_character(0x78, false), None);
    }

    /// A text longer than the 32,767 characters a Windows field allows by itself can still be typed in.
    #[test]
    fn a_long_text_can_be_typed_in() {
        let (hwnd, _) = hidden(|_, _| {});
        let long = "word ".repeat(8_000);
        let lengths = [true, false].map(|multiline| {
            let e = field(hwnd, &long, multiline);
            unsafe { SendMessageW(e, WM_CHAR, Some(WPARAM(0x61)), Some(LPARAM(1))) };
            state(hwnd).unwrap().edit().unwrap().text().len()
        });
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        assert_eq!(lengths, [40_001, 40_001]);
    }

    /// Windows refuses the drawing surface for a while (the graphics driver is being reset): the window stays, and is
    /// drawn once the surface can be made.
    #[test]
    fn a_refused_surface_is_tried_again() {
        use crate::canvas::REFUSE;
        let (hwnd, _) = hidden(|_, _| {});
        // (alone on its thread, but the switch is for every window of the tests: the others only draw a little later)
        REFUSE.store(3, Ordering::Relaxed);
        unsafe { SendMessageW(hwnd, WM_PAINT, None, None) };
        let st = state(hwnd).unwrap();
        let missed = st.missed.get();
        let armed = unsafe { KillTimer(Some(hwnd), RETRY_TIMER) }.is_ok();
        // (a window that is not shown is given no WM_PAINT: the test sends it)
        for _ in 0..20 {
            unsafe { SendMessageW(hwnd, WM_PAINT, None, None) };
        }
        let after = st.missed.get();
        let drawn = st.canvas.borrow_mut().ready();
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        assert!(missed > 0 && armed, "another image was not asked for");
        assert!(after == 0 && drawn, "never drawn again");
    }

    /// A window that is put away gives its surface back; it is drawn again when it returns.
    #[test]
    fn a_window_put_away_gives_its_surface_back() {
        let (hwnd, _) = hidden(|_, _| {});
        let st = state(hwnd).unwrap();
        let has = || st.canvas.borrow().has_surface();
        // (a few images: another test may be having Windows refuse the surfaces)
        let draw = || {
            for _ in 0..20 {
                unsafe { SendMessageW(hwnd, WM_PAINT, None, None) };
            }
        };
        draw();
        let before = has();
        // (pictures and glass given back: the surface stays)
        Window { hwnd }.forget_images(&[1, 2]);
        Window { hwnd }.glass_rest();
        assert!(!before || has());
        Window { hwnd }.rest();
        unsafe { SendMessageW(hwnd, WM_SIZE, None, None) };
        let away = has();
        unsafe { SendMessageW(hwnd, WM_SHOWWINDOW, Some(WPARAM(1)), None) };
        draw();
        let back = has() && !st.asleep.get();
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        assert_eq!((before, away, back), (true, false, true));
    }

    /// A minimized window has no room for a page: nothing is drawn until it is back, then it is, at once.
    #[test]
    fn a_minimized_window_is_not_drawn() {
        let (hwnd, _) = hidden(|_, _| {});
        // (a few times: another test may be having Windows refuse the surfaces)
        let images = |msg, wp| {
            IMAGES.with(|n| n.set(0));
            for _ in 0..20 {
                unsafe { SendMessageW(hwnd, msg, Some(WPARAM(wp as usize)), None) };
            }
            IMAGES.with(Cell::get)
        };
        let before = images(WM_PAINT, 0);
        // (what Windows sets when it minimizes a window: this one is never shown)
        let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) };
        unsafe { SetWindowLongPtrW(hwnd, GWL_STYLE, style | WS_MINIMIZE.0 as isize) };
        let away = (images(WM_SIZE, SIZE_MINIMIZED), images(WM_PAINT, 0));
        unsafe { SetWindowLongPtrW(hwnd, GWL_STYLE, style) };
        let back = images(WM_SIZE, SIZE_RESTORED);
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        assert!(before > 0 && back > 0, "drawn {before} times before, {back} after");
        assert_eq!(away, (0, 0), "drawn while minimized");
    }

    /// The end of the session and a new taskbar reach the application; a cancelled sign out does not.
    #[test]
    fn the_end_of_the_session_and_a_new_taskbar_are_told() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let s = seen.clone();
        let (hwnd, _) = hidden(move |ev, _| match ev {
            Event::EndSession => s.borrow_mut().push("end"),
            Event::TaskbarCreated => s.borrow_mut().push("taskbar"),
            _ => {}
        });
        let agreed = unsafe { SendMessageW(hwnd, WM_QUERYENDSESSION, None, None) };
        unsafe {
            SendMessageW(hwnd, WM_ENDSESSION, Some(WPARAM(0)), None);
            SendMessageW(hwnd, taskbar_created(), None, None);
            SendMessageW(hwnd, WM_ENDSESSION, Some(WPARAM(1)), None);
            let _ = DestroyWindow(hwnd);
        }
        assert_eq!(agreed.0, 1);
        assert_eq!(*seen.borrow(), ["taskbar", "end"]);
    }

    /// Finding 6: a window of another kind carrying the mark is not taken for the running app; the kit's is.
    #[test]
    fn only_a_plume_window_is_found() {
        let name = format!("PlumeTestMark{}", std::process::id());
        let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
        unsafe {
            let other = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!(""), WS_POPUP, 0, 0, 10, 10, None, None, None, None).unwrap();
            let _ = SetPropW(other, windows::core::PCWSTR(wide.as_ptr()), Some(windows::Win32::Foundation::HANDLE(1 as _)));
            let found_other = find(&name).map(|w| w.hwnd);
            let (hwnd, _) = hidden(|_, _| {});
            Window { hwnd }.mark(&name);
            let found_kit = find(&name).map(|w| w.hwnd);
            let _ = DestroyWindow(hwnd);
            let _ = DestroyWindow(other);
            assert_eq!(found_other, None, "another program's window was taken for the app");
            assert_eq!(found_kit, Some(hwnd));
        }
    }

    /// Finding 6: which program counts as a Plume app of this folder.
    #[test]
    fn a_program_of_this_folder() {
        use std::path::Path;
        assert!(same_folder(Path::new(r"C:\Plume Test\Programs\plume-notepad.exe"), Path::new(r"c:\plume test\programs\PLUME-NOTEPAD.EXE")));
        // the copy still running after an update was renamed next to the new one
        assert!(same_folder(Path::new(r"C:\Plume Test\Programs\plume-notepad.exe.old"), Path::new(r"C:\Plume Test\Programs\plume-notepad.exe")));
        assert!(!same_folder(Path::new(r"C:\Users\someone\Downloads\plume-notepad.exe"), Path::new(r"C:\Plume Test\Programs\plume-notepad.exe")));
        assert!(!same_folder(Path::new("plume-notepad.exe"), Path::new("plume-notepad.exe")));
        // two forms of one existing folder
        let tmp = std::env::temp_dir();
        assert!(same_folder(&tmp.join(".").join("a.exe"), &tmp.join("b.exe")));
    }

    /// Alt+Tab away and back: the open field has the keyboard again. Not one that was left before, nor one that is gone.
    #[test]
    fn a_field_has_the_keyboard_again_when_its_window_returns() {
        let (hwnd, _) = hidden(|_, _| {});
        let win = Window { hwnd };
        let focus = || unsafe { GetFocus() };
        // (what Windows sends when another program comes in front, and when this one is back)
        let away = |minimized: bool| unsafe {
            // (minimized: the keyboard goes first)
            if minimized {
                let _ = SetFocus(None);
            }
            SendMessageW(hwnd, WM_ACTIVATE, Some(WPARAM(WA_INACTIVE as usize)), None);
            let _ = SetFocus(None);
            pump(20, || false);
        };
        let back = || unsafe {
            SendMessageW(hwnd, WM_ACTIVATE, Some(WPARAM(WA_ACTIVE as usize)), None);
        };
        let e = field(hwnd, "some words", false);
        unsafe { SendMessageW(e, 0x00B1, Some(WPARAM(2)), Some(LPARAM(4))) };
        let mut seen = vec![("opened", focus() == e)];
        for minimized in [false, true] {
            away(minimized);
            seen.push(("away", focus() != e));
            back();
            seen.push(("back", focus() == e && BACK.with(|b| b.replace(0)) == 1));
        }
        unsafe { SendMessageW(e, WM_CHAR, Some(WPARAM(0x61)), Some(LPARAM(1))) };
        let typed = state(hwnd).unwrap().edit().unwrap().text();
        // left for the window itself (a click elsewhere, Tab)
        unsafe {
            let _ = SetFocus(Some(hwnd));
        }
        away(false);
        back();
        seen.push(("left before", focus() == hwnd));
        // the keyboard is nowhere, and a click in the window takes it: not the field
        field(hwnd, "x", false);
        unsafe {
            let _ = SetFocus(None);
            SendMessageW(hwnd, WM_LBUTTONDOWN, Some(WPARAM(MK_LBUTTON)), Some(LPARAM(0)));
            SendMessageW(hwnd, WM_LBUTTONUP, None, Some(LPARAM(0)));
        }
        seen.push(("a click", focus() == hwnd));
        // closed by the app while the window is away
        field(hwnd, "x", false);
        away(false);
        win.edit_hide();
        back();
        seen.push(("closed", focus() == hwnd));
        seen.push(("nothing told", BACK.with(|b| b.replace(0)) == 0));
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        for (what, right) in seen {
            assert!(right, "{what}");
        }
        assert_eq!(typed, "soa words", "the selection is the one from before");
    }

    /// The size asked for is the size obtained, on each screen of the PC whatever its scale, and stays it start after start.
    #[test]
    fn a_window_keeps_its_size_on_every_screen() {
        for (area, dpi) in screens() {
            let asked = Placement { x: area.left + 60, y: area.top + 40, w: 640, h: 420, maximized: false };
            let mut place = asked;
            for _ in 0..2 {
                let o = Options {
                    title: "test".into(),
                    size: (500.0, 400.0),
                    min: (100.0, 100.0),
                    dark: false,
                    background: Color::hex(0),
                    activate: false,
                    placement: Some(place),
                };
                let win = create_hidden(&gfx(), o, |_| Box::new(quiet())).unwrap();
                place = win.placement().unwrap();
                let (on, drawn) = (unsafe { GetDpiForWindow(win.hwnd) }, state(win.hwnd).unwrap().canvas.borrow().scale());
                unsafe {
                    let _ = DestroyWindow(win.hwnd);
                }
                assert_eq!((on, drawn), (dpi, dpi as f32 / 96.0 * zoom()), "the scale of its screen");
            }
            assert_eq!(place, asked, "on a screen at {dpi} dpi");
        }
    }

    /// The work area and the scale of each screen.
    fn screens() -> Vec<(RECT, u32)> {
        use windows::Win32::{
            Graphics::Gdi::{EnumDisplayMonitors, HMONITOR},
            UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        };
        unsafe extern "system" fn each(m: HMONITOR, _: HDC, r: *mut RECT, lp: LPARAM) -> windows::core::BOOL {
            unsafe {
                let (mut x, mut y) = (96, 96);
                let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
                (*(lp.0 as *mut Vec<(RECT, u32)>)).push((*r, x));
            }
            true.into()
        }
        let mut all = Vec::new();
        unsafe {
            let _ = windows::Win32::UI::HiDpi::SetThreadDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut all as *mut Vec<(RECT, u32)> as isize));
        }
        all
    }

    fn gfx() -> Rc<Gfx> {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        }
        Rc::new(Gfx::new().unwrap())
    }

    fn quiet() -> Probe {
        Probe { on: Box::new(|_, _| {}), closed: Default::default(), late_paints: Default::default() }
    }

    /// A press whose release never comes (another window took the mouse; the button is up when the pointer is back) is
    /// told once. An ordinary press, move, release is not, nor the app giving the mouse back by itself.
    #[test]
    fn a_drag_whose_release_never_comes_is_told() {
        let ups = Rc::new(Cell::new(0));
        let (u, gives) = (ups.clone(), Rc::new(Cell::new(false)));
        let g = gives.clone();
        let (hwnd, _) = hidden(move |ev, cx| match ev {
            Event::MouseUp { .. } => u.set(u.get() + 1),
            Event::MouseMove { .. } if g.get() => cx.capture(false),
            _ => {}
        });
        let (other, _) = hidden(|_, _| {});
        let at = LPARAM(50 << 16 | 50);
        let send = |msg, held: usize| unsafe {
            SendMessageW(hwnd, msg, Some(WPARAM(held)), Some(at));
        };
        let lost = || LOST.with(|l| l.replace(0));
        let mut seen = Vec::new();
        send(WM_LBUTTONDOWN, MK_LBUTTON);
        send(WM_MOUSEMOVE, MK_LBUTTON);
        send(WM_LBUTTONUP, 0);
        send(WM_MOUSEMOVE, 0);
        seen.push(("an ordinary drag", lost(), ups.take()));
        send(WM_LBUTTONDOWN, MK_LBUTTON);
        unsafe { SetCapture(other) };
        send(WM_MOUSEMOVE, 0);
        seen.push(("another window took the mouse", lost(), ups.take()));
        unsafe {
            let _ = ReleaseCapture();
        }
        send(WM_LBUTTONDOWN, MK_LBUTTON);
        send(WM_MOUSEMOVE, MK_LBUTTON);
        send(WM_MOUSEMOVE, 0);
        send(WM_MOUSEMOVE, 0);
        seen.push(("released elsewhere", lost(), ups.take()));
        let captured = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetCapture() };
        gives.set(true);
        send(WM_LBUTTONDOWN, MK_LBUTTON);
        send(WM_MOUSEMOVE, MK_LBUTTON);
        gives.set(false);
        send(WM_MOUSEMOVE, 0);
        seen.push(("given back by the app", lost(), ups.take()));
        // the maximize button: its press comes from the frame, its release from the window
        unsafe { SendMessageW(hwnd, WM_NCLBUTTONDOWN, Some(WPARAM(HTMAXBUTTON as usize)), Some(at)) };
        send(WM_LBUTTONUP, 0);
        seen.push(("the maximize button", lost(), ups.take()));
        // a click made by the keyboard on a control
        click(hwnd, pt(5.0, 5.0), Button::Left);
        seen.push(("a click without the mouse", lost(), ups.take()));
        unsafe {
            let _ = DestroyWindow(hwnd);
            let _ = DestroyWindow(other);
        }
        let right = [
            ("an ordinary drag", 0, 1),
            ("another window took the mouse", 1, 0),
            ("released elsewhere", 1, 0),
            ("given back by the app", 0, 0),
            ("the maximize button", 0, 1),
            ("a click without the mouse", 0, 1),
        ];
        assert_eq!(seen, right);
        assert!(captured.is_invalid(), "the window kept the mouse");
    }

    /// The application was in a dialog of its own when the drag was lost: it hears it right after.
    #[test]
    fn a_drag_lost_during_a_dialog_is_told_after_it() {
        let during = Rc::new(Cell::new(usize::MAX));
        let d = during.clone();
        let (other, _) = hidden(|_, _| {});
        let (hwnd, _) = hidden(move |ev, _| {
            if let Event::MouseDown { .. } = ev {
                unsafe { SetCapture(other) };
                d.set(LOST.with(Cell::get));
            }
        });
        unsafe { SendMessageW(hwnd, WM_LBUTTONDOWN, Some(WPARAM(MK_LBUTTON)), Some(LPARAM(0))) };
        pump(1000, || LOST.with(Cell::get) == 1);
        unsafe {
            let _ = ReleaseCapture();
            let _ = DestroyWindow(hwnd);
            let _ = DestroyWindow(other);
        }
        assert_eq!((during.get(), LOST.with(Cell::get)), (0, 1));
    }

    /// Two pixels stay free on the edge where a taskbar hides, and only there; without one, the whole screen.
    #[test]
    fn a_maximized_window_leaves_an_edge_to_a_hidden_taskbar() {
        // (1920 x 1080: Windows has taken the borders off, but not at the top, 8 pixels over the screen)
        let r = RECT { left: 0, top: -8, right: 1920, bottom: 1080 };
        let at = |bars| {
            let z = zoomed(r, 8, bars);
            (z.left, z.top, z.right, z.bottom)
        };
        assert_eq!(at([false; 4]), (0, 0, 1920, 1080));
        assert_eq!(at([true, false, false, false]), (2, 0, 1920, 1080));
        assert_eq!(at([false, true, false, false]), (0, 2, 1920, 1080));
        assert_eq!(at([false, false, true, false]), (0, 0, 1918, 1080));
        assert_eq!(at([false, false, false, true]), (0, 0, 1920, 1078));
    }

    #[test]
    fn a_minimized_window_knows_it_was_maximized() {
        let at = |show: SHOW_WINDOW_CMD, flags| maximized(&WINDOWPLACEMENT { showCmd: show.0 as u32, flags, ..Default::default() });
        let none = WINDOWPLACEMENT_FLAGS(0);
        assert!(at(SW_SHOWMAXIMIZED, none) && at(SW_SHOWMINIMIZED, WPF_RESTORETOMAXIMIZED));
        assert!(!at(SW_SHOWNORMAL, none) && !at(SW_SHOWMINIMIZED, none));
        // (a window that is back at its normal size: the flag is a memory of before)
        assert!(!at(SW_SHOWNORMAL, WPF_RESTORETOMAXIMIZED));
    }

    /// A copy that is about to close does not take what another start hands it.
    #[test]
    fn a_window_about_to_close_takes_nothing() {
        let got = Rc::new(Cell::new(0));
        let g = got.clone();
        // (what it is handed while it finishes something, or asks a last question)
        let last = Rc::new(Cell::new(None));
        let (l, at) = (last.clone(), Rc::new(Cell::new(HWND::default())));
        let a = at.clone();
        let (hwnd, _) = hidden(move |ev, _| match ev {
            Event::Opened(_) => g.set(g.get() + 1),
            Event::Close => l.set(Some(Window { hwnd: a.get() }.hand("d"))),
            _ => {}
        });
        at.set(hwnd);
        let win = Window { hwnd };
        let before = win.hand("a");
        win.close();
        let closing = win.hand("b");
        pump(1000, || gone(hwnd));
        assert_eq!((before, closing, last.get(), win.hand("c"), got.get()), (Handed::Taken, Handed::NotNow, Some(Handed::NotNow), Handed::NotNow, 1));
    }

    /// A window still busy with a text after the time given has it; the next one, which it never heard, is not taken.
    #[test]
    fn a_text_is_taken_only_if_the_window_has_it() {
        let got = Arc::new(Mutex::new(Vec::new()));
        let g = got.clone();
        let (ready, wait) = std::sync::mpsc::channel();
        let there = std::thread::spawn(move || {
            let (hwnd, _) = hidden(move |ev, _| {
                if let Event::Opened(text) = ev {
                    g.lock().unwrap().push(text.clone());
                    std::thread::sleep(Duration::from_millis(1500));
                }
            });
            ready.send(hwnd.0 as isize).unwrap();
            pump(6000, || gone(hwnd));
        });
        let win = Window { hwnd: HWND(wait.recv().unwrap() as _) };
        let answers = (win.hand_within("long", 300), win.hand_within("next", 300));
        win.close();
        there.join().unwrap();
        assert_eq!(answers, (Handed::Taken, Handed::NotNow));
        assert_eq!(*got.lock().unwrap(), ["long"]);
    }

    /// The window is back while its app is in a dialog of its own: it hears that its field has the keyboard right after.
    #[test]
    fn a_field_that_is_back_during_a_dialog_is_told_after_it() {
        let at = Rc::new(Cell::new(HWND::default()));
        let a = at.clone();
        let (hwnd, _) = hidden(move |ev, _| {
            if let Event::Timer(1) = ev {
                unsafe {
                    let _ = SetFocus(None);
                    SendMessageW(a.get(), WM_ACTIVATE, Some(WPARAM(WA_ACTIVE as usize)), None);
                }
            }
        });
        at.set(hwnd);
        let e = field(hwnd, "x", false);
        unsafe { SendMessageW(hwnd, WM_TIMER, Some(WPARAM(1)), None) };
        let (focused, during) = (unsafe { GetFocus() } == e, BACK.with(Cell::get));
        pump(1000, || BACK.with(Cell::get) == 1);
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        assert_eq!((focused, during, BACK.with(Cell::get)), (true, 0, 1));
    }

    /// What follows shows real windows: run it on a desktop nobody sees (docs/ai/crates/plume-ui/tests.md).
    fn shown(place: Option<Placement>) -> Window {
        let o = Options {
            title: "test".into(),
            size: (500.0, 400.0),
            min: (100.0, 100.0),
            dark: false,
            background: Color::hex(0),
            activate: true,
            placement: place,
        };
        create(&gfx(), o, |_| Box::new(quiet())).unwrap()
    }

    #[test]
    #[ignore = "shows windows: on a desktop nobody sees"]
    fn seen_the_place_of_a_window() {
        for (area, dpi) in screens() {
            for maximized in [false, true] {
                let asked = Placement { x: area.left + 60, y: area.top + 40, w: 640, h: 420, maximized };
                let win = shown(Some(asked));
                pump(200, || false);
                assert_eq!(win.placement(), Some(asked), "at {dpi} dpi");
                win.minimize();
                pump(200, || false);
                assert!(win.is_minimized());
                assert_eq!(win.placement(), Some(asked), "minimized, at {dpi} dpi");
                unsafe {
                    let _ = DestroyWindow(win.hwnd);
                }
            }
        }
    }

    #[test]
    #[ignore = "shows windows: on a desktop nobody sees"]
    fn seen_the_keyboard_of_a_field() {
        use windows::Win32::UI::Input::KeyboardAndMouse::SetActiveWindow;
        let (win, other) = (shown(None), shown(None));
        let to = |w: Window| {
            unsafe {
                let _ = SetActiveWindow(w.hwnd);
            }
            pump(100, || false);
        };
        to(win);
        let e = field(win.hwnd, "words", false);
        assert_eq!(unsafe { GetFocus() }, e);
        to(other);
        assert_eq!(unsafe { GetFocus() }, other.hwnd);
        to(win);
        assert_eq!(unsafe { GetFocus() }, e, "after another window");
        let told = || BACK.with(|b| b.replace(0));
        assert_eq!(told(), 1);
        win.minimize();
        pump(200, || false);
        assert_ne!(unsafe { GetFocus() }, e, "minimized");
        unsafe {
            let _ = ShowWindow(win.hwnd, SW_RESTORE);
        }
        to(win);
        assert_eq!((unsafe { GetFocus() }, told()), (e, 1), "after it was minimized");
        // the client area of a maximized window, without a hidden taskbar, is the work area to the pixel
        win.toggle_maximize();
        pump(200, || false);
        let mut r = RECT::default();
        unsafe {
            let _ = GetClientRect(win.hwnd, &mut r);
        }
        let a = work_area(win.hwnd).unwrap();
        println!("hidden bars: {:?}", hidden_bars(win.hwnd));
        assert_eq!((r.right, r.bottom), (a.right - a.left, a.bottom - a.top));
        unsafe {
            let _ = DestroyWindow(win.hwnd);
            let _ = DestroyWindow(other.hwnd);
        }
    }
}
