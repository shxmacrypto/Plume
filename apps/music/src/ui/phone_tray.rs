//! "Keep serving my phone when I close Plume Music" (Settings > Phone, off by default): the window's close button then
//! hides the window, pauses the music and leaves an icon near the clock (Open Plume Music / Stop serving my phone /
//! Quit), the way Plume Viewer stays reachable. Nothing starts with Windows. Also: whether Windows puts this PC to
//! sleep on its own (read only, never changed).

use super::{App, with_app};
use crate::i18n::tr;
use plume_ui::{Cx, Sender};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Shell::{NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW},
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, PCWSTR},
};

/// The message the icon sends to the window.
pub const WM_TRAY: u32 = WM_APP + 0x3a1;
pub const MENU_OPEN: u32 = 1;
pub const MENU_STOP: u32 = 2;
pub const MENU_QUIT: u32 = 3;
pub const MENU_MINI: u32 = 4;

/// The option is on and the phone link runs: the close button hides instead of quitting.
pub static KEEP: AtomicBool = AtomicBool::new(false);
/// "Quit" was chosen: the next close really quits.
pub static QUITTING: AtomicBool = AtomicBool::new(false);
/// The window is hidden, the icon is near the clock.
pub static IN_TRAY: AtomicBool = AtomicBool::new(false);
/// Tries left to put the icon near the clock (0: it is there, or Explorer will say when it can be).
static MISSING: AtomicU32 = AtomicU32::new(0);
const TRIES: u32 = 30;

fn data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut d = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 7,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        ..Default::default()
    };
    unsafe {
        if let Ok(inst) = GetModuleHandleW(None) {
            d.hIcon = LoadIconW(Some(inst.into()), PCWSTR(1 as _)).unwrap_or_default();
        }
    }
    for (i, u) in tr("Plume Music: serving your phone").encode_utf16().take(d.szTip.len() - 1).enumerate() {
        d.szTip[i] = u;
    }
    d
}

fn tray_add(hwnd: HWND) {
    put(hwnd, TRIES);
    IN_TRAY.store(true, Ordering::SeqCst);
}

/// The icon put near the clock; when Explorer is busy or away, `tries` more, one at each `tick`.
fn put(hwnd: HWND, tries: u32) {
    let d = data(hwnd);
    let there = unsafe { Shell_NotifyIconW(NIM_ADD, &d).as_bool() || Shell_NotifyIconW(NIM_MODIFY, &d).as_bool() };
    MISSING.store(if there { 0 } else { tries }, Ordering::SeqCst);
}

/// Explorer started again (it crashed, Windows was updated) and forgot every icon: without this one, a hidden Plume
/// Music could not be reached any more.
pub fn again(hwnd: HWND) {
    if IN_TRAY.load(Ordering::SeqCst) {
        put(hwnd, TRIES);
    }
}

/// Every tick of the window (every 2 s while it is hidden).
pub fn tick(hwnd: HWND) {
    let left = MISSING.load(Ordering::SeqCst);
    if left > 0 && IN_TRAY.load(Ordering::SeqCst) {
        put(hwnd, left - 1);
    }
}

fn tray_remove(hwnd: HWND) {
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &data(hwnd));
    }
    IN_TRAY.store(false, Ordering::SeqCst);
}

fn menu(hwnd: HWND) -> u32 {
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return 0 };
        let _ = AppendMenuW(m, MF_STRING, MENU_OPEN as usize, &HSTRING::from(tr("Open Plume Music")));
        let _ = AppendMenuW(m, MF_STRING, MENU_MINI as usize, &HSTRING::from(tr("Mini player")));
        let _ = AppendMenuW(m, MF_STRING, MENU_STOP as usize, &HSTRING::from(tr("Stop serving my phone")));
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(m, MF_STRING, MENU_QUIT as usize, &HSTRING::from(tr("Quit")));
        let _ = SetMenuDefaultItem(m, MENU_OPEN, 0);
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // (the menu closes on a click elsewhere only if the window is in front)
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, p.x, p.y, Some(0), hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(m);
        cmd.0 as u32
    }
}

fn show(hwnd: HWND, sender: &Sender) {
    tray_remove(hwnd);
    sender.send(|h, cx| {
        if let Some(app) = with_app(h) {
            app.phone_from_tray(cx);
        }
    });
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd);
    }
}

fn quit(hwnd: HWND) {
    QUITTING.store(true, Ordering::SeqCst);
    tray_remove(hwnd);
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

/// A choice of the icon's menu (the test hook takes the same way).
pub fn act(hwnd: HWND, cmd: u32, sender: &Sender) {
    match cmd {
        MENU_OPEN => show(hwnd, sender),
        MENU_STOP => {
            // the phone link off, then Plume Music ends like a closed window
            sender.send(|h, cx| {
                if let Some(app) = with_app(h) {
                    app.phone_stop_serving(cx);
                }
            });
            quit(hwnd);
        }
        MENU_QUIT => quit(hwnd),
        // (the icon stays: Plume Music is still near the clock, the mini player alone is on the screen)
        MENU_MINI => {
            sender.send(|h, cx| {
                if let Some(app) = with_app(h) {
                    app.win.timer(super::TICK, Some(250));
                    app.mini_open(cx);
                }
            });
        }
        _ => {}
    }
}

/// The window's messages this needs (called first by the hook in main.rs).
pub fn hook(hwnd: HWND, msg: u32, lp: LPARAM, sender: &Sender) -> Option<LRESULT> {
    match msg {
        WM_CLOSE if KEEP.load(Ordering::SeqCst) && !QUITTING.load(Ordering::SeqCst) => {
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            tray_add(hwnd);
            sender.send(|h, cx| {
                if let Some(app) = with_app(h) {
                    app.phone_to_tray(cx);
                }
            });
            Some(LRESULT(0))
        }
        WM_TRAY => {
            match lp.0 as u32 {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => show(hwnd, sender),
                WM_RBUTTONUP | WM_CONTEXTMENU => act(hwnd, menu(hwnd), sender),
                _ => {}
            }
            Some(LRESULT(0))
        }
        // Plume Music started again while it waits near the clock: the window comes back (plume-ui does the rest)
        WM_COPYDATA if IN_TRAY.load(Ordering::SeqCst) => {
            show(hwnd, sender);
            None
        }
        WM_DESTROY => {
            if IN_TRAY.load(Ordering::SeqCst) {
                tray_remove(hwnd);
            }
            None
        }
        _ => None,
    }
}

/// Minutes before Windows puts this PC to sleep by itself, on the power source in use now (None: never). Read only.
pub fn sleep_minutes() -> Option<u32> {
    // (a test build can show the warning on a PC that never sleeps; the real setting is never changed)
    #[cfg(feature = "test-hook")]
    if let Some(m) = std::env::var("PLUME_MUSIC_SLEEP_MIN").ok().and_then(|v| v.parse().ok()) {
        return Some(m);
    }
    use windows::{
        Win32::{
            Foundation::{HLOCAL, LocalFree},
            System::Power::{GetSystemPowerStatus, PowerGetActiveScheme, PowerReadACValueIndex, PowerReadDCValueIndex, SYSTEM_POWER_STATUS},
        },
        core::GUID,
    };
    // the "Sleep" group and its "Sleep after" setting
    const SLEEP: GUID = GUID::from_u128(0x238c9fa8_0aad_41ed_83f4_97be242c8f20);
    const AFTER: GUID = GUID::from_u128(0x29f6c1db_86da_48c5_9fdb_f2b67b1f44da);
    unsafe {
        let mut scheme: *mut GUID = std::ptr::null_mut();
        if PowerGetActiveScheme(None, &mut scheme).is_err() || scheme.is_null() {
            return None;
        }
        let mut st = SYSTEM_POWER_STATUS::default();
        let on_battery = GetSystemPowerStatus(&mut st).is_ok() && st.ACLineStatus == 0;
        let mut secs = 0u32;
        // (the two functions answer in two different types: 0 is success for both)
        let ok = if on_battery {
            PowerReadDCValueIndex(None, Some(scheme), Some(&SLEEP), Some(&AFTER), &mut secs) == 0
        } else {
            PowerReadACValueIndex(None, Some(scheme), Some(&SLEEP), Some(&AFTER), &mut secs).0 == 0
        };
        let _ = LocalFree(Some(HLOCAL(scheme as _)));
        (ok && secs > 0).then(|| secs.div_ceil(60))
    }
}

impl App {
    /// The window was closed with the option on: quiet and saved, the link goes on.
    pub(super) fn phone_to_tray(&mut self, cx: &mut Cx) {
        if self.st.playing {
            self.toggle_play(cx);
        }
        if self.overlay.as_ref().is_some_and(|o| o.on) {
            self.set_overlay(false, cx);
        }
        if self.jam.is_some() {
            self.jam_leave(cx);
        }
        self.mini_close(cx);
        self.lib.save();
        self.set.save();
        // next to nothing while hidden: no animation, the window's clock slowed from 4 times a second to once in 2 s
        self.check_hidden();
        self.kick(cx);
        self.toast = None;
        self.win.timer(super::TICK, Some(2000));
    }

    /// Back from the icon: the window's own pace again.
    pub(super) fn phone_from_tray(&mut self, cx: &mut Cx) {
        self.win.timer(super::TICK, Some(250));
        self.check_hidden();
        self.kick(cx);
        cx.repaint();
    }

    /// "Stop serving my phone" in the icon's menu.
    pub(super) fn phone_stop_serving(&mut self, cx: &mut Cx) {
        if self.phone.svc.take().is_some() {
            crate::link::set_on(false);
        }
        KEEP.store(false, Ordering::SeqCst);
        cx.repaint();
    }
}

#[cfg(test)]
mod tests {
    /// Read only, on this PC's own power plan: a number of minutes or "never", never a failure.
    #[test]
    fn the_sleep_setting_is_read() {
        let m = super::sleep_minutes();
        assert!(m.is_none_or(|m| m > 0 && m < 100_000), "{m:?}");
    }
}
