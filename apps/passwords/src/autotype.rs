//! Auto-type: the user name, Tab, the password (and Enter if asked) typed into the window in front, as if typed on
//! the keyboard. Characters go as Unicode, so the keyboard layout does not matter. Windows refuses this for
//! programs run as administrator (unless Plume Passwords is too).
//!
//! In a test build with PLUME_PASSWORDS_FAKE_INPUT set, nothing is typed: what would be typed is written to that
//! file, as lengths only (never the secrets themselves).

use std::sync::atomic::{AtomicIsize, Ordering};
use windows::Win32::{
    Foundation::HWND,
    UI::{
        Accessibility::{HWINEVENTHOOK, SetWinEventHook},
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, SendInput, VIRTUAL_KEY,
            VK_CONTROL, VK_LWIN, VK_MENU, VK_RETURN, VK_RWIN, VK_SHIFT, VK_TAB,
        },
        WindowsAndMessaging::{
            EVENT_SYSTEM_FOREGROUND, GWL_EXSTYLE, GetClassNameW, GetForegroundWindow, GetWindowLongW, GetWindowTextW, IsWindow, IsWindowVisible, OBJID_WINDOW,
            SetForegroundWindow, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WS_EX_TOOLWINDOW,
        },
    },
};
use zeroize::Zeroizing;

pub enum Step {
    Text(Zeroizing<String>),
    Tab,
    Enter,
}

/// The window in front, and its title.
pub fn foreground() -> (HWND, String) {
    let h = unsafe { GetForegroundWindow() };
    (h, title_of(h))
}

fn title_of(h: HWND) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// The last window that came to the front and was not ours (0: none yet).
static LAST_OTHER: AtomicIsize = AtomicIsize::new(0);

/// A window a person types into: not the taskbar, the desktop, the window switcher or a tool window.
fn typable(h: HWND) -> bool {
    if h.is_invalid() || unsafe { !IsWindowVisible(h).as_bool() } || title_of(h).is_empty() {
        return false;
    }
    if unsafe { GetWindowLongW(h, GWL_EXSTYLE) } as u32 & WS_EX_TOOLWINDOW.0 != 0 {
        return false;
    }
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    let class = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
    !matches!(
        class.as_str(),
        "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Progman"
            | "WorkerW"
            | "XamlExplorerHostIslandWindow"
            | "MultitaskingViewFrame"
            | "TaskSwitcherWnd"
            | "ForegroundStaging"
    )
}

unsafe extern "system" fn on_foreground(_: HWINEVENTHOOK, _: u32, h: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object == OBJID_WINDOW.0 && typable(h) {
        LAST_OTHER.store(h.0 as isize, Ordering::Relaxed);
    }
}

/// From now on, each window that comes to the front (other than ours) is noted at that moment: where the Auto-type
/// button types. Once, on the interface thread (the notices arrive with its messages).
pub fn watch_foreground() {
    unsafe {
        SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(on_foreground), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
    }
}

/// The last window that came to the front and was not ours, with its title as it is now.
pub fn last_other() -> Option<(isize, String)> {
    let h = HWND(LAST_OTHER.load(Ordering::Relaxed) as _);
    if h.is_invalid() || unsafe { !IsWindow(Some(h)).as_bool() } {
        return None;
    }
    let title = title_of(h);
    (!title.is_empty()).then_some((h.0 as isize, title))
}

fn key(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 } } }
}

fn fake_log() -> Option<std::path::PathBuf> {
    #[cfg(feature = "test-hook")]
    if let Some(p) = std::env::var_os("PLUME_PASSWORDS_FAKE_INPUT") {
        return Some(p.into());
    }
    None
}

/// What the fake log says for these steps (lengths, never the text).
pub fn describe(steps: &[Step]) -> String {
    steps
        .iter()
        .map(|s| match s {
            Step::Text(t) => format!("text:{}", t.chars().count()),
            Step::Tab => "key:tab".into(),
            Step::Enter => "key:enter".into(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Types the steps into `target` (brought to the front first). Runs on its own thread: it waits for the keys of the
/// shortcut to be released, so Ctrl or Alt still held does not turn letters into shortcuts.
pub fn type_into(target: HWND, title: String, steps: Vec<Step>, done: impl FnOnce(bool) + Send + 'static) {
    let target_v = target.0 as isize;
    std::thread::spawn(move || {
        let target = HWND(target_v as _);
        if let Some(path) = fake_log() {
            use std::io::Write;
            let ok = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .and_then(|mut f| writeln!(f, "into \"{}\": {}", title.replace('"', "'"), describe(&steps)))
                .is_ok();
            done(ok);
            return;
        }
        unsafe {
            let _ = SetForegroundWindow(target);
            // up to two seconds for Ctrl, Alt, Shift and Windows to be released
            for _ in 0..100 {
                let held = [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN].iter().any(|vk| GetAsyncKeyState(vk.0 as i32) < 0);
                if !held {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            std::thread::sleep(std::time::Duration::from_millis(120));
        }
        let sent_all = send_steps(
            &steps,
            || unsafe { GetForegroundWindow() } == target,
            send_step,
            || {
                // let the page react to Tab (focus moves to the next field)
                std::thread::sleep(std::time::Duration::from_millis(60))
            },
        );
        drop(steps);
        done(sent_all);
    });
}

/// Sends the steps one after the other (`send`, then `pause`), each only while the target is still in front
/// (`in_front` asked again before every step): a window that comes to the front in between (a pop-up, a click
/// elsewhere) never gets the password meant for the target. False: stopped, or not all of them were sent.
fn send_steps(steps: &[Step], mut in_front: impl FnMut() -> bool, mut send: impl FnMut(&Step) -> bool, pause: impl Fn()) -> bool {
    for s in steps {
        if !in_front() || !send(s) {
            return false;
        }
        pause();
    }
    true
}

/// One step as keys, to the window in front. False: Windows did not take all of them.
fn send_step(s: &Step) -> bool {
    let mut inputs: Vec<INPUT> = Vec::new();
    match s {
        Step::Text(t) => {
            for u in t.encode_utf16() {
                inputs.push(key(0, u, KEYEVENTF_UNICODE));
                inputs.push(key(0, u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
            }
        }
        Step::Tab => {
            inputs.push(key(VK_TAB.0, 0, KEYBD_EVENT_FLAGS(0)));
            inputs.push(key(VK_TAB.0, 0, KEYEVENTF_KEYUP));
        }
        Step::Enter => {
            inputs.push(key(VK_RETURN.0, 0, KEYBD_EVENT_FLAGS(0)));
            inputs.push(key(VK_RETURN.0, 0, KEYEVENTF_KEYUP));
        }
    }
    let n = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
    // the inputs held the characters: overwrite them
    for i in &mut inputs {
        i.Anonymous.ki.wScan = 0;
    }
    n as usize == inputs.len()
}

/// Words of a window title worth matching against entries ("Sign in – Example – Plume Web" → sign, example, plume…).
fn words(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() >= 3).map(String::from).collect()
}

/// How well an entry fits a window title (0: not at all). Its address host counts most, then its title.
pub fn score(title: &str, entry_title: &str, url: &str) -> u32 {
    let t = title.to_lowercase();
    let host = crate::csv::host_of(url);
    let mut s = 0;
    if !host.is_empty() {
        let name = host.split('.').rev().nth(1).unwrap_or(&host);
        if t.contains(&host) {
            // the longer the address, the more precise: shop.example.net beats example.net
            s += 10 + host.len().min(40) as u32 / 4;
        } else if name.len() >= 3 && words(&t).iter().any(|w| w == name) {
            s += 6;
        }
    }
    let et = entry_title.to_lowercase();
    if !et.is_empty() && et.len() >= 3 && t.contains(&et) {
        s += 5;
    } else if words(&et).iter().any(|w| words(&t).contains(w)) {
        s += 2;
    }
    s
}

/// The logins that fit a window, best first (empty: none fits). `logins`: (index, title, address, favorite) of each
/// login that has something to type.
///
/// The shortcut never types one of them by itself: the only thing it knows of the window is its title, and a
/// browser's title is written by the page it shows. A page on `paypa1-login.example` titled "paypal.com – Log in"
/// gives exactly the title the real site gives. The person picks from the list, which shows the window it types
/// into; the best match is chosen already, so Enter types it.
pub fn rank(window_title: &str, logins: &[(usize, &str, &str, bool)]) -> Vec<usize> {
    let mut scored: Vec<(u32, bool, usize)> =
        logins.iter().map(|&(i, title, url, fav)| (score(window_title, title, url), fav, i)).filter(|s| s.0 > 0).collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
    scored.into_iter().map(|s| s.2).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_and_describing() {
        assert!(score("Sign in - Example - Plume Web", "Example", "https://accounts.example.com/login") >= 6);
        assert!(score("login.example.org — Mozilla Firefox", "", "https://login.example.org") >= 10);
        assert_eq!(score("Untitled - Notepad", "Example", "https://example.com"), 0);
        let t = "Shop checkout - shop.example.net";
        assert!(score(t, "Shop", "https://shop.example.net") > score(t, "example.net", "https://example.net/login"));
        let steps = vec![Step::Text(Zeroizing::new("user".into())), Step::Tab, Step::Text(Zeroizing::new("secret!".into())), Step::Enter];
        assert_eq!(describe(&steps), "text:4 key:tab text:7 key:enter");
    }

    /// The window in front is checked before each step, not once: if another window comes to the front after the
    /// user name (a pop-up, a click elsewhere), the password is not typed into it. Fake input only: nothing is sent.
    #[test]
    fn focus_lost_between_steps_stops_typing() {
        let steps = vec![Step::Text(Zeroizing::new("user".into())), Step::Tab, Step::Text(Zeroizing::new("secret!".into())), Step::Enter];
        // the target is in front for the first two checks (user name, Tab), then another window takes the front
        for lost_after in 0..steps.len() {
            let mut checks = 0;
            let mut sent: Vec<String> = Vec::new();
            let ok = send_steps(
                &steps,
                || {
                    checks += 1;
                    checks <= lost_after
                },
                |s| {
                    sent.push(describe(std::slice::from_ref(s)));
                    true
                },
                || {},
            );
            let want: Vec<String> = steps[..lost_after].iter().map(|s| describe(std::slice::from_ref(s))).collect();
            assert_eq!(sent, want, "focus lost after {lost_after} step(s): steps sent to the other window");
            assert!(!ok, "lost after {lost_after}: reported as typed");
        }
        // in front all along: everything goes, in order
        let mut sent = Vec::new();
        assert!(send_steps(
            &steps,
            || true,
            |s| {
                sent.push(describe(std::slice::from_ref(s)));
                true
            },
            || {}
        ));
        assert_eq!(sent.join(" "), "text:4 key:tab text:7 key:enter");
    }

    /// P1: a window's title is written by the page it shows. A phishing page titled like the bank must not get the
    /// bank's password typed into it by itself: the person picks, and sees the window it goes to.
    #[test]
    fn a_title_alone_never_types_by_itself() {
        let logins = [(0, "PayPal", "https://www.paypal.com/signin", false), (1, "Bank", "https://bank.example", true), (2, "Mail", "", false)];
        // what Chrome shows for <title>paypal.com – Log in</title> on paypa1-login.example
        let phishing = "paypal.com – Log in – Google Chrome";
        // only a list comes out (there is nothing to "type at once"): the best match first, waiting for the person
        assert_eq!(rank(phishing, &logins), vec![0]);
        // the real site gives the same title: a title cannot tell them apart
        assert_eq!(rank("PayPal: Log in – paypal.com – Google Chrome", &logins), vec![0]);
        // several or none: as before
        assert_eq!(rank("Bank and PayPal - paypal.com", &logins), vec![0, 1]);
        assert_eq!(rank("Untitled - Notepad", &logins), Vec::<usize>::new());
    }
}
