//! Windows around the launcher: the floating box's window (no frame, no taskbar button, hidden until called),
//! the shortcut that calls it, the icon near the clock, the start with Windows, and opening what was picked.
//! In tests, nothing is opened: what would have been opened is written down instead (`actions`).

use std::{
    cell::Cell,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use windows::{
    Win32::{
        Foundation::{ERROR_CANCELLED, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            Dwm::{DWMWA_CLOAK, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute},
            Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint},
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI},
            Input::KeyboardAndMouse::{
                HOT_KEY_MODIFIERS, MAPVK_VK_TO_CHAR, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, MapVirtualKeyW, RegisterHotKey, UnregisterHotKey,
            },
            Shell::{
                DefSubclassProc, ILCreateFromPathW, ILFree, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
                SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, SHOpenFolderAndSelectItems, SetWindowSubclass, Shell_NotifyIconW, ShellExecuteExW,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, PCWSTR, w},
};

// ───────────────────────── test mode ─────────────────────────

static TEST: AtomicBool = AtomicBool::new(false);
static ACTIONS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// From now on nothing is opened, copied or registered for real: it is written down (tests).
#[cfg_attr(not(feature = "test-hook"), allow(dead_code))]
pub fn set_test_mode() {
    TEST.store(true, Ordering::Relaxed);
}

pub fn test_mode() -> bool {
    TEST.load(Ordering::Relaxed)
}

/// What would have been opened, in test mode.
#[cfg_attr(not(feature = "test-hook"), allow(dead_code))]
pub fn actions() -> Vec<String> {
    ACTIONS.lock().unwrap().clone()
}

fn note(s: String) {
    ACTIONS.lock().unwrap().push(s);
}

/// Writes down why the box went away (tests only).
pub fn test_note(s: &str) {
    if test_mode() {
        note(s.to_string());
    }
}

// ───────────────────────── opening ─────────────────────────

/// Runs `f` on a thread of its own, ready for the shell: what Windows does to open something can take long (a disk asleep,
/// a server that does not answer, its own question to the person), and the box must answer to its shortcut meanwhile.
pub fn apart(f: impl FnOnce() + Send + 'static) {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    std::thread::spawn(move || unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        f();
        if com {
            CoUninitialize();
        }
    });
}

/// False: Windows could not. (Its own words for it are not shown: the box says it.) To call through `apart`.
fn shell(verb: PCWSTR, target: &str) -> bool {
    if test_mode() {
        note(format!("{} {target}", unsafe { verb.to_string() }.unwrap_or_default()));
        return !target.contains("plume-test-refused");
    }
    let wide = HSTRING::from(target);
    let folder = start_folder(target).map(|p| HSTRING::from(p.as_os_str()));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        // (the thread ends right after)
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: verb,
        lpFile: PCWSTR(wide.as_ptr()),
        lpDirectory: folder.as_ref().map_or(PCWSTR::null(), |f| PCWSTR(f.as_ptr())),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // (the person who says "No" to Windows' question was refused nothing)
    unsafe { ShellExecuteExW(&mut info) }.map_or_else(|e| e.code() == ERROR_CANCELLED.to_hresult(), |_| true)
}

/// The folder a program works in when it starts: a file's own folder, as when it is opened from a folder's window; the
/// person's folder for the shortcut of an app (Windows prefers the one written in the shortcut) and for an app of the
/// Store. Never the launcher's own.
fn start_folder(target: &str) -> Option<PathBuf> {
    let on_disk = target.as_bytes().get(1) == Some(&b':') || target.starts_with(r"\\");
    if on_disk && !target.to_lowercase().ends_with(".lnk") {
        return Path::new(target).parent().map(Path::to_path_buf);
    }
    (on_disk || target.starts_with("shell:")).then(|| std::env::var_os("USERPROFILE").map(PathBuf::from)).flatten()
}

/// Opens a file, a shortcut, an app of the Apps folder, a settings page or a web address.
pub fn open(target: &str) -> bool {
    shell(w!("open"), target)
}

/// Starts a program or a shortcut as administrator (Windows asks first).
pub fn run_as_admin(target: &str) -> bool {
    shell(w!("runas"), target)
}

/// Windows' "Open with" for a file.
pub fn open_with(target: &str) -> bool {
    shell(w!("openas"), target)
}

/// What a shortcut opens (None: not a shortcut, or one that opens no file).
pub fn link_target(path: &str) -> Option<String> {
    use windows::{
        Win32::{
            System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ},
            UI::Shell::{IShellLinkW, ShellLink},
        },
        core::Interface,
    };
    if !path.to_lowercase().ends_with(".lnk") {
        return None;
    }
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(path), STGM_READ).ok()?;
        let mut buf = [0u16; 1024];
        link.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
        let s = String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(buf.len())]);
        (!s.is_empty()).then_some(s)
    }
}

/// Shows a file or folder selected in its folder.
pub fn reveal(path: &Path) -> bool {
    if test_mode() {
        note(format!("reveal {}", path.display()));
        return true;
    }
    // Plume FEx when it opens folders, otherwise the Windows shell
    if plume_ui::folder::fex().is_some() {
        plume_ui::folder::show(path);
        return true;
    }
    unsafe {
        let pidl = ILCreateFromPathW(&HSTRING::from(path.as_os_str()));
        if pidl.is_null() {
            return false;
        }
        let ok = SHOpenFolderAndSelectItems(pidl, None, 0).is_ok();
        ILFree(Some(pidl));
        ok
    }
}

/// Puts a text in the clipboard (through the window); in tests, only written down.
pub fn copy(win: &plume_ui::Window, text: &str) -> bool {
    if test_mode() {
        note(format!("copy {text}"));
        return true;
    }
    win.copy_text(text)
}

// ───────────────────────── the shortcut ─────────────────────────

pub const HOTKEY_ID: i32 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub vk: u32,
}

/// The name of a key in the settings file, the same on every keyboard.
fn key_name(vk: u32) -> Option<String> {
    Some(match vk {
        0x20 => "Space".into(),
        0x09 => "Tab".into(),
        0x0D => "Enter".into(),
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(vk)?.to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0xBA => ";".into(),
        0xBB => "=".into(),
        0xBC => ",".into(),
        0xBD => "-".into(),
        0xBE => ".".into(),
        0xBF => "/".into(),
        0xC0 => "`".into(),
        0xDE => "'".into(),
        _ => return None,
    })
}

impl Hotkey {
    /// "Alt+Space", "Ctrl+Shift+K", "Win+Alt+F1".
    pub fn parse(s: &str) -> Option<Hotkey> {
        let mut h = Hotkey::default();
        let parts: Vec<String> = s.split('+').map(|p| p.trim().to_lowercase()).collect();
        let (key, mods) = parts.split_last()?;
        for m in mods {
            match m.as_str() {
                "ctrl" | "control" => h.ctrl = true,
                "alt" => h.alt = true,
                "shift" | "maj" => h.shift = true,
                "win" | "windows" => h.win = true,
                _ => return None,
            }
        }
        h.vk = (0..=0xFF).find(|&vk| key_name(vk).is_some_and(|n| n.to_lowercase() == *key))?;
        h.valid().then_some(h)
    }

    /// A shortcut needs a modifier (a lone letter would be taken from every app).
    pub fn valid(&self) -> bool {
        self.held() && key_name(self.vk).is_some()
    }

    /// Ctrl, Alt or Win is held.
    pub fn held(&self) -> bool {
        self.ctrl || self.alt || self.win
    }

    /// As it is written in the settings file, and read back by `parse`.
    pub fn label(&self) -> String {
        self.written(key_name(self.vk).unwrap_or_default())
    }

    /// As it is shown: a key with a sign by the one it has on the keyboard in use (the key of "'" in the United States is
    /// the one of "²" in France).
    pub fn shown(&self) -> String {
        self.shown_on(|vk| unsafe { MapVirtualKeyW(vk, MAPVK_VK_TO_CHAR) })
    }

    fn shown_on(&self, sign: impl Fn(u32) -> u32) -> String {
        let name = key_name(self.vk).unwrap_or_default();
        if !matches!(self.vk, 0xBA..=0xC0 | 0xDE) {
            return self.written(name);
        }
        // (the high bit: a dead key, such as "^")
        let sign = char::from_u32(sign(self.vk) & 0xFFFF).filter(|c| !c.is_control() && !c.is_whitespace());
        self.written(sign.map_or(name, String::from))
    }

    fn written(&self, key: String) -> String {
        let mut s = String::new();
        for (on, name) in [(self.ctrl, "Ctrl"), (self.win, "Win"), (self.alt, "Alt"), (self.shift, "Shift")] {
            if on {
                s.push_str(name);
                s.push('+');
            }
        }
        s.push_str(&key);
        s
    }

    fn mods(&self) -> HOT_KEY_MODIFIERS {
        let mut m = MOD_NOREPEAT;
        for (on, f) in [(self.ctrl, MOD_CONTROL), (self.alt, MOD_ALT), (self.shift, MOD_SHIFT), (self.win, MOD_WIN)] {
            if on {
                m |= f;
            }
        }
        m
    }
}

/// Takes the shortcut for the window (false: another app already has it).
pub fn register_hotkey(hwnd: HWND, h: &Hotkey) -> bool {
    unsafe {
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_ID);
        RegisterHotKey(Some(hwnd), HOTKEY_ID, h.mods(), h.vk).is_ok()
    }
}

/// Takes the shortcut written in the settings (tests: only PLUME_LAUNCHER_HOTKEY, never the real one; none: it counts as
/// taken).
pub fn take_hotkey(hwnd: HWND, set: &str) -> bool {
    let wanted = if test_mode() { std::env::var("PLUME_LAUNCHER_HOTKEY").ok() } else { Some(set.to_string()) };
    wanted.as_deref().and_then(Hotkey::parse).is_none_or(|h| register_hotkey(hwnd, &h))
}

pub fn unregister_hotkey(hwnd: HWND) {
    unsafe {
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_ID);
    }
}

// ───────────────────────── the floating box's window ─────────────────────────

thread_local! {
    /// The box may be on screen (anything else that would show it, like the window kit's first show, is refused).
    static MAY_SHOW: Cell<bool> = const { Cell::new(false) };
}

unsafe extern "system" fn popup_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    unsafe {
        match msg {
            WM_WINDOWPOSCHANGING if !MAY_SHOW.with(|m| m.get()) => {
                let pos = &mut *(lp.0 as *mut WINDOWPOS);
                pos.flags &= !SWP_SHOWWINDOW;
                DefSubclassProc(hwnd, msg, wp, lp)
            }
            // no edge to resize or drag: all of it is the box
            WM_NCHITTEST => LRESULT(HTCLIENT as isize),
            _ => DefSubclassProc(hwnd, msg, wp, lp),
        }
    }
}

/// The keys Windows' text field keeps for itself (the right arrow at the end of the text, Page Up and Down, Ctrl with
/// a letter, the menu key): the box sees them first, and the field has those it does nothing with.
unsafe extern "system" fn field_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_DOWN, VK_ESCAPE, VK_RETURN, VK_TAB, VK_UP};
    const EM_GETSEL: u32 = 0x00B0;
    thread_local!(static MUTE: Cell<bool> = const { Cell::new(false) });
    unsafe {
        let vk = wp.0 as u16;
        if msg == WM_KEYDOWN && ![VK_RETURN.0, VK_ESCAPE.0, VK_TAB.0, VK_UP.0, VK_DOWN.0].contains(&vk) {
            let mods = plume_ui::window::mods_for(vk);
            let (mut a, mut b) = (0u32, 0u32);
            SendMessageW(h, EM_GETSEL, Some(WPARAM(&mut a as *mut u32 as usize)), Some(LPARAM(&mut b as *mut u32 as isize)));
            let end = a == b && b as i32 >= GetWindowTextLengthW(h);
            let done =
                GetParent(h).ok().and_then(|p| plume_ui::Window { hwnd: p }.with(|a, cx| crate::ui::with_app(a).is_some_and(|a| a.on_key(vk, mods, end, cx))));
            MUTE.with(|m| m.set(done == Some(true)));
            if done == Some(true) {
                return LRESULT(0);
            }
        }
        // (the letter of a key just used: "Ctrl+Shift+C" must not copy the field too)
        if msg == WM_CHAR && MUTE.with(|m| m.replace(false)) {
            return LRESULT(0);
        }
        DefSubclassProc(h, msg, wp, lp)
    }
}

/// The longest text that can be typed or pasted in the box: what is longer is cut there. (Every name is compared with it
/// at each letter: a pasted file of one long line would stop the box for seconds.)
pub const LONGEST: usize = 2000;

/// The box sees the keys of its text field (once shown).
pub fn watch_field(hwnd: HWND) {
    const EM_SETLIMITTEXT: u32 = 0x00C5;
    unsafe {
        if let Ok(edit) = GetWindow(hwnd, GW_CHILD) {
            SendMessageW(edit, EM_SETLIMITTEXT, Some(WPARAM(LONGEST)), None);
            let _ = SetWindowSubclass(edit, Some(field_proc), 77, 0);
        }
    }
}

/// Turns a window of the kit into the floating box: no frame, no taskbar button, above the others, rounded
/// corners and the shadow of Windows 11; and it stays hidden until `place` shows it.
pub fn make_popup(hwnd: HWND) {
    unsafe {
        SetWindowLongPtrW(hwnd, GWL_STYLE, (WS_POPUP | WS_CLIPCHILDREN).0 as isize);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (WS_EX_TOOLWINDOW | WS_EX_TOPMOST).0 as isize);
        let round = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as _, 4);
        let _ = SetWindowSubclass(hwnd, Some(popup_proc), 1, 0);
    }
}

/// Hides or uncovers the window for the compositor only (it can be drawn while nobody sees it).
pub fn cloak(hwnd: HWND, on: bool) {
    let v: i32 = on as i32;
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, &v as *const i32 as _, 4);
    }
}

/// Where the mouse is on the screen.
pub fn mouse() -> Option<(i32, i32)> {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) }.is_ok().then_some((p.x, p.y))
}

/// The work area (pixels) and scale of the screen under the mouse.
pub fn screen_under_mouse() -> (RECT, f32) {
    unsafe {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let mon = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        (mi.rcWork, dx as f32 / 96.0)
    }
}

/// The height of the work area under the mouse, in DIP of the box.
pub fn room() -> f32 {
    let (work, scale) = screen_under_mouse();
    (work.bottom - work.top) as f32 / (scale * plume_ui::window::zoom()).max(0.1)
}

/// Places the box (size in DIP) centered on the screen under the mouse, `top` under the top of its work area, and shows
/// it.
pub fn place(hwnd: HWND, w: f32, h: f32, top: f32, activate: bool) {
    MAY_SHOW.with(|m| m.set(true));
    unsafe {
        let (work, scale) = screen_under_mouse();
        // the size of the interface chosen in Plume Suite, on top of the screen's scale
        let scale = scale * plume_ui::window::zoom();
        let put = |scale: f32, flags: SET_WINDOW_POS_FLAGS| {
            let (pw, ph) = ((w * scale).round() as i32, (h * scale).round() as i32);
            let x = work.left + (work.right - work.left - pw) / 2;
            let y = work.top + (top * scale).round() as i32;
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, pw, ph, flags);
        };
        put(scale, SWP_NOACTIVATE);
        // another screen with another scale: the window has taken it, its size follows
        let now = GetDpiForWindow(hwnd) as f32 / 96.0 * plume_ui::window::zoom();
        let show = if activate { SWP_SHOWWINDOW } else { SWP_SHOWWINDOW | SWP_NOACTIVATE };
        put(now, show);
        if activate {
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

/// New height of the box (DIP), its top staying where it is.
pub fn set_height(hwnd: HWND, w: f32, h: f32) {
    unsafe {
        let s = GetDpiForWindow(hwnd) as f32 / 96.0 * plume_ui::window::zoom();
        let _ = SetWindowPos(hwnd, None, 0, 0, (w * s).round() as i32, (h * s).round() as i32, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

pub fn hide(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
    MAY_SHOW.with(|m| m.set(false));
}

/// Draws the hidden box once, out of sight, so the first call shows it as fast as the next ones.
pub fn warm_up(hwnd: HWND) {
    cloak(hwnd, true);
    MAY_SHOW.with(|m| m.set(true));
    unsafe {
        let _ = SetWindowPos(hwnd, None, -32000, -32000, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        let _ = windows::Win32::Graphics::Gdi::UpdateWindow(hwnd);
    }
    hide(hwnd);
    cloak(hwnd, false);
}

pub fn visible(hwnd: HWND) -> bool {
    unsafe { IsWindowVisible(hwnd).as_bool() }
}

// ───────────────────────── the icon near the clock ─────────────────────────

/// The message the icon sends to the window.
pub const WM_TRAY: u32 = WM_APP + 60;
pub const MENU_OPEN: u32 = 1;
pub const MENU_SETTINGS: u32 = 2;
pub const MENU_QUIT: u32 = 3;

fn tray_data(hwnd: HWND, tip: &str) -> NOTIFYICONDATAW {
    let mut d = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        ..Default::default()
    };
    unsafe {
        if let Ok(inst) = GetModuleHandleW(None) {
            d.hIcon = LoadIconW(Some(inst.into()), PCWSTR(1 as _)).unwrap_or_default();
        }
    }
    for (i, u) in tip.encode_utf16().take(d.szTip.len() - 1).enumerate() {
        d.szTip[i] = u;
    }
    d
}

pub fn tray_add(hwnd: HWND, tip: &str) {
    unsafe {
        let d = tray_data(hwnd, tip);
        if !Shell_NotifyIconW(NIM_ADD, &d).as_bool() {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
        }
    }
}

pub fn tray_remove(hwnd: HWND) {
    unsafe {
        let d = tray_data(hwnd, "");
        let _ = Shell_NotifyIconW(NIM_DELETE, &d);
    }
}

/// The icon's menu; returns the chosen command (0: none).
pub fn tray_menu(hwnd: HWND, open: &str, settings: &str, quit: &str) -> u32 {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return 0 };
        let _ = AppendMenuW(menu, MF_STRING, MENU_OPEN as usize, &HSTRING::from(open));
        let _ = AppendMenuW(menu, MF_STRING, MENU_SETTINGS as usize, &HSTRING::from(settings));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, MENU_QUIT as usize, &HSTRING::from(quit));
        let _ = SetMenuDefaultItem(menu, MENU_OPEN, 0);
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // the menu closes when clicking elsewhere only if the window is in front
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, p.x, p.y, Some(0), hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        cmd.0 as u32
    }
}

// ───────────────────────── start with Windows ─────────────────────────

/// The Run key. Tests never touch the real one: PLUME_LAUNCHER_RUN_KEY, or a test key of Plume's.
fn run_key() -> String {
    if let Ok(k) = std::env::var("PLUME_LAUNCHER_RUN_KEY") {
        return k;
    }
    if test_mode() {
        return r"Software\Plume\LauncherTestRun".into();
    }
    plume_ui::startup::RUN.to_string()
}
const RUN_VALUE: &str = "Plume Launcher";

pub fn autostart() -> bool {
    plume_ui::startup::on(&run_key(), RUN_VALUE)
}

pub fn set_autostart(on: bool) -> bool {
    let command = std::env::current_exe().ok().filter(|_| on).map(|exe| format!("\"{}\" --background", exe.display()));
    (!on || command.is_some()) && plume_ui::startup::set(&run_key(), RUN_VALUE, command.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A script opened from the box runs in its own folder, not in the launcher's.
    #[test]
    fn a_program_starts_in_its_own_folder() {
        assert_eq!(start_folder(r"D:\Work\build.bat"), Some(PathBuf::from(r"D:\Work")));
        assert_eq!(start_folder(r"\\server\share\tools\run.cmd"), Some(PathBuf::from(r"\\server\share\tools")));
        let home = std::env::var_os("USERPROFILE").map(PathBuf::from);
        assert_eq!(start_folder(r"C:\menu\Paint.lnk"), home);
        assert_eq!(start_folder(r"shell:AppsFolder\x!App"), home);
        assert_eq!((start_folder("ms-settings:display"), start_folder("https://example.com")), (None, None));
    }

    /// For real, by hand only (on a desktop of its own): `cargo test -p plume-launcher opened_by_windows -- --ignored`.
    /// A program that shows nothing; a file that is not there, which is refused without a window of Windows.
    #[test]
    #[ignore = "Windows really opens something"]
    fn opened_by_windows() {
        let (tx, rx) = std::sync::mpsc::channel();
        let program = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\rundll32.exe");
        apart(move || tx.send((open(&program.display().to_string()), open(r"C:\nothing here\x.txt"))).unwrap());
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(30)), Ok((true, false)));
    }

    #[test]
    fn shortcuts() {
        let h = Hotkey::parse("Alt+Space").unwrap();
        assert!(h.alt && !h.ctrl && h.vk == 0x20);
        assert_eq!(h.label(), "Alt+Space");
        assert_eq!(Hotkey::parse("ctrl + shift + k").unwrap().label(), "Ctrl+Shift+K");
        assert_eq!(Hotkey::parse("Win+Alt+F12").unwrap().label(), "Win+Alt+F12");
        // a modifier is needed, and the key must exist
        assert_eq!(Hotkey::parse("Space"), None);
        assert_eq!(Hotkey::parse("Shift+A"), None);
        assert_eq!(Hotkey::parse("Alt+Nope"), None);
        assert_eq!(Hotkey::parse("Hyper+A"), None);
    }

    /// What the file says of each key does not depend on the keyboard; what is shown does, for the signs only.
    #[test]
    fn signs_are_shown_as_on_the_keyboard() {
        let mut n = 0;
        for vk in 0..=0xFF {
            let h = Hotkey { ctrl: true, vk, ..Hotkey::default() };
            assert!(h.held());
            if h.valid() {
                assert_eq!(Hotkey::parse(&h.label()), Some(h), "{}", h.label());
                n += 1;
            }
        }
        assert_eq!(n, 3 + 36 + 24 + 8);
        // (a French keyboard)
        let french = |vk: u32| match vk {
            0xDE => '²' as u32,
            0xBB => '=' as u32,
            0xBA => '$' as u32,
            0xC0 => 0x8000_0000 | 'Ù' as u32,
            _ => 'z' as u32,
        };
        let on = |vk| Hotkey { alt: true, vk, ..Hotkey::default() };
        assert_eq!((on(0xDE).shown_on(french).as_str(), on(0xDE).label().as_str()), ("Alt+²", "Alt+'"));
        assert_eq!((on(0xC0).shown_on(french).as_str(), on(0xBA).shown_on(french).as_str()), ("Alt+Ù", "Alt+$"));
        assert_eq!((on(0x41).shown_on(french).as_str(), on(0x20).shown_on(french).as_str()), ("Alt+A", "Alt+Space"));
        assert_eq!(on(0xBC).shown_on(|_| 0), "Alt+,", "a keyboard that does not say");
        // a key that is no shortcut (an arrow), with Ctrl held or not
        assert!(!Hotkey { ctrl: true, vk: 0x26, ..Hotkey::default() }.valid());
        assert!(!Hotkey { shift: true, vk: 0x41, ..Hotkey::default() }.held());
    }
}
