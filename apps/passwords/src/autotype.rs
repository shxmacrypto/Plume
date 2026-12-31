//! Auto-type: the user name, Tab, the password (and Enter if asked) typed into the window in front, as if typed on
//! the keyboard. Characters go as Unicode, so the keyboard layout does not matter. Windows refuses this for
//! programs run as administrator (unless Plume Passwords is too).
//!
//! In a test build with PLUME_PASSWORDS_FAKE_INPUT set, nothing is typed: what would be typed is written to that
//! file, as lengths only (never the secrets themselves).

use std::sync::atomic::{AtomicIsize, Ordering};
use windows::Win32::{
    Foundation::{CloseHandle, E_ACCESSDENIED, HANDLE, HWND},
    Security::{GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TokenIntegrityLevel},
    System::Threading::{OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION},
    UI::{
        Accessibility::{HWINEVENTHOOK, SetWinEventHook},
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, SendInput, VIRTUAL_KEY,
            VK_CONTROL, VK_LWIN, VK_MENU, VK_RETURN, VK_RWIN, VK_SHIFT, VK_TAB,
        },
        WindowsAndMessaging::{
            EVENT_SYSTEM_FOREGROUND, GWL_EXSTYLE, GetClassNameW, GetForegroundWindow, GetWindowLongW, GetWindowTextW, GetWindowThreadProcessId, IsWindow,
            IsWindowVisible, OBJID_WINDOW, SetForegroundWindow, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WS_EX_TOOLWINDOW,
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

/// The rights level of a program (its mandatory label: 0x2000 for a usual one, 0x3000 run as administrator, 0x4000 Windows
/// itself). None: Windows does not say.
fn rights(pid: u32) -> Option<u32> {
    unsafe {
        let p = Handle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?);
        let mut token = HANDLE::default();
        if let Err(e) = OpenProcessToken(p.0, TOKEN_QUERY, &mut token) {
            // (a program with more rights than this one does not let it look)
            return (e.code() == E_ACCESSDENIED).then_some(u32::MAX);
        }
        let token = Handle(token);
        // (a label is a head and an identifier of one part: far smaller than this)
        let mut buf = [0u64; 16];
        let mut len = 0;
        GetTokenInformation(token.0, TokenIntegrityLevel, Some(buf.as_mut_ptr().cast()), size_of_val(&buf) as u32, &mut len).ok()?;
        let label = &*buf.as_ptr().cast::<TOKEN_MANDATORY_LABEL>();
        let n = *GetSidSubAuthorityCount(label.Label.Sid);
        (n > 0).then(|| *GetSidSubAuthority(label.Label.Sid, n as u32 - 1))
    }
}

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// The window belongs to a program with more rights than this one (run as administrator, a question of Windows): the keys
/// sent to it are dropped by Windows, which says nothing of it.
pub fn out_of_reach(target: HWND) -> bool {
    #[cfg(feature = "test-hook")]
    if std::env::var_os("PLUME_PASSWORDS_FAKE_ADMIN").is_some() {
        return true;
    }
    let mut pid = 0;
    if unsafe { GetWindowThreadProcessId(target, Some(&mut pid)) } == 0 {
        return false;
    }
    matches!((rights(pid), rights(std::process::id())), (Some(theirs), Some(ours)) if theirs > ours)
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
            // up to two seconds for Ctrl, Alt, Shift and Windows to be released (still held: nothing is typed, the
            // letters would be shortcuts and Tab would change window)
            let held = || [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN].iter().any(|vk| GetAsyncKeyState(vk.0 as i32) < 0);
            let mut waited = 0;
            while held() {
                if waited == 100 {
                    drop(steps);
                    return done(false);
                }
                waited += 1;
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

/// Words found in the titles of any site: they say nothing about which one it is.
const COMMON: &[&str] = &[
    "log",
    "login",
    "logon",
    "sign",
    "signin",
    "signup",
    "account",
    "accounts",
    "user",
    "users",
    "password",
    "home",
    "homepage",
    "page",
    "pages",
    "site",
    "website",
    "web",
    "online",
    "shop",
    "store",
    "checkout",
    "cart",
    "welcome",
    "new",
    "tab",
    "app",
    "apps",
    "portal",
    "official",
    "secure",
    "security",
    "the",
    "and",
    "for",
    "your",
    "you",
    "with",
    "www",
    "com",
    "net",
    "org",
    "http",
    "https",
    "profile",
    "work",
    "personal",
    "settings",
    "windows",
    "microsoft",
    "google",
    // the same in the other languages of Plume
    "connexion",
    "connecter",
    "compte",
    "accueil",
    "boutique",
    "bienvenue",
    "votre",
    "mot",
    "passe",
    "des",
    "les",
    "une",
    "pour",
    "iniciar",
    "sesión",
    "sesion",
    "cuenta",
    "inicio",
    "tienda",
    "acceder",
    "acceso",
    "anmelden",
    "anmeldung",
    "einloggen",
    "konto",
    "startseite",
    "willkommen",
    "shopping",
    "der",
    "die",
    "das",
    "und",
    "ihr",
    "accedi",
    "accesso",
    "conto",
    "negozio",
    "benvenuto",
    "entrar",
    "conta",
    "início",
    "loja",
    "sessão",
    "inloggen",
    "welkom",
    "winkel",
    "het",
    "een",
    "zaloguj",
    "logowanie",
    "strona",
    "główna",
    "sklep",
    "giriş",
    "hesap",
    "anasayfa",
    "mağaza",
    "ログイン",
    "登录",
    "首页",
];

/// The programs that end a window's title with their own name, and are not what it is about.
const BROWSERS: &[&str] = &[
    "google chrome",
    "chrome",
    "chromium",
    "mozilla firefox",
    "firefox",
    "microsoft edge",
    "edge",
    "brave",
    "opera",
    "vivaldi",
    "plume web",
    "librewolf",
    "waterfox",
    "tor browser",
    "arc",
    "zen browser",
    "duckduckgo",
    "internet explorer",
    "yandex",
    "yandex browser",
    "floorp",
];

/// A window's title in small letters, without the browser's name at its end ("GitHub - Google Chrome" → "github").
fn page_title(title: &str) -> String {
    // (Edge writes "Microsoft\u{200b} Edge")
    let t: String = title.to_lowercase().chars().filter(|c| !matches!(c, '\u{200b}'..='\u{200f}' | '\u{feff}')).collect();
    let ours = |s: &str| {
        let s = s.trim();
        BROWSERS.iter().any(|b| s.strip_prefix(b).is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '('])))
    };
    let cut = [" - ", " – ", " — "].iter().filter_map(|sep| t.rfind(sep).map(|i| (i, i + sep.len()))).max();
    match cut {
        Some((end, start)) if ours(&t[start..]) => t[..end].trim().to_string(),
        None if ours(&t) => String::new(),
        _ => t,
    }
}

/// Words of a title worth matching against entries ("sign in – example" → example).
fn words(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() >= 3 && !COMMON.contains(w)).map(String::from).collect()
}

/// `what` is in `text` as whole words (a script without spaces between words: anywhere). `inner`: also not a part of a
/// longer address ("example.com" is not in "example.com.evil.test" nor in "my-example.com").
fn holds(text: &str, what: &str, inner: bool) -> bool {
    let word = |c: char| c.is_alphanumeric() && c < '\u{3000}' || inner && c == '-';
    text.match_indices(what).any(|(i, _)| {
        let before = text[..i].chars().next_back();
        let mut after = text[i + what.len()..].chars();
        let next = after.next();
        let longer = inner && next == Some('.') && after.next().is_some_and(char::is_alphanumeric);
        !before.is_some_and(word) && !next.is_some_and(word) && !longer
    })
}

/// The name of a site in its address: "accounts.example.com" → "example", "bank.com.br" → "bank". None: it has none (a
/// number, a public ending alone).
fn site_name(host: &str) -> Option<&str> {
    let host = host.split(':').next().unwrap_or(host);
    let parts: Vec<&str> = host.split('.').collect();
    if parts.iter().all(|p| p.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    let n = parts.len();
    if n == 1 {
        return Some(host);
    }
    // the second half of endings such as com.br, co.uk, gouv.fr
    const SECOND: &[&str] = &[
        "com", "co", "org", "net", "gov", "gob", "gouv", "edu", "ac", "or", "ne", "go", "gen", "web", "nom", "info", "biz", "mil", "sch", "ltd", "plc", "asso",
    ];
    let two = parts[n - 1].len() == 2 && SECOND.contains(&parts[n - 2]);
    if two { n.checked_sub(3).map(|i| parts[i]) } else { Some(parts[n - 2]) }
}

/// From this score on, a login fits the window well enough to be chosen already in the shortcut's list: its address, the
/// name of its site or its whole title is there. A word in common only lists it.
pub const SURE: u32 = 5;

/// How well an entry fits a window title (0: not at all). Its address host counts most, then its title.
pub fn score(title: &str, entry_title: &str, url: &str) -> u32 {
    let t = page_title(title);
    let host = crate::csv::host_of(url);
    let mut s = 0;
    if !host.is_empty() {
        let name = site_name(&host).filter(|n| n.len() >= 3);
        if holds(&t, &host, true) {
            // the longer the address, the more precise: shop.example.net beats example.net
            s += 10 + host.len().min(40) as u32 / 4;
        } else if name.is_some_and(|n| holds(&t, n, false)) {
            s += 6;
        }
    }
    let et = entry_title.trim().to_lowercase();
    let (mine, theirs) = (words(&et), words(&t));
    if et.len() >= 3 && holds(&t, &et, false) && (!mine.is_empty() || s > 0 || is_name(&et)) {
        s += 5;
    } else if mine.iter().any(|w| theirs.contains(w)) {
        s += 2;
    }
    s
}

/// The whole title of an entry is one of the common words, but also the name of a site ("Google", "Microsoft").
fn is_name(title: &str) -> bool {
    matches!(title, "google" | "microsoft" | "windows")
}

/// The logins that fit a window and their scores, best first (empty: none fits). `logins`: (index, title, address, favorite) of each
/// login that has something to type.
///
/// The shortcut never types one of them by itself: the only thing it knows of the window is its title, and a
/// browser's title is written by the page it shows. A page on `paypa1-login.example` titled "paypal.com – Log in"
/// gives exactly the title the real site gives. The person picks from the list, which shows the window it types
/// into; the best match is chosen already, so Enter types it.
pub fn rank(window_title: &str, logins: &[(usize, &str, &str, bool)]) -> Vec<(usize, u32)> {
    let mut scored: Vec<(u32, bool, usize)> =
        logins.iter().map(|&(i, title, url, fav)| (score(window_title, title, url), fav, i)).filter(|s| s.0 > 0).collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
    scored.into_iter().map(|s| (s.2, s.0)).collect()
}

/// The shortcut's list and the login chosen in it already. `found`: the logins that fit the window (best first,
/// from `rank`). None fits: every login is listed. None fits well (`SURE`): none is chosen, so Enter types nothing until
/// the person picks one (a login meant for another site never goes by a reflex press).
pub fn pick_list(found: &[(usize, u32)], entries: &[crate::vault::Entry]) -> (Vec<String>, Option<String>) {
    if found.is_empty() {
        let all = entries.iter().filter(|e| e.kind == crate::vault::Kind::Login).map(|e| e.id.clone()).collect();
        return (all, None);
    }
    let ids: Vec<String> = found.iter().map(|&(i, _)| entries[i].id.clone()).collect();
    let first = ids.first().filter(|_| found[0].1 >= SURE).cloned();
    (ids, first)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// This program is not out of its own reach, nor is a window that is gone; a level is read for it.
    #[test]
    fn rights_of_a_program() {
        let ours = rights(std::process::id()).unwrap();
        assert!((0x1000..=0x4000).contains(&ours), "{ours:#x}");
        assert_eq!(rights(0), None);
        assert!(!out_of_reach(HWND(std::ptr::null_mut())));
        // SAFETY: a window of this thread, never shown, destroyed here
        unsafe {
            use windows::{Win32::UI::WindowsAndMessaging::*, core::w};
            let h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), None, WS_POPUP, 0, 0, 10, 10, None, None, None, None).unwrap();
            let reach = out_of_reach(h);
            let _ = DestroyWindow(h);
            assert!(!reach);
        }
    }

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
        let rank = |t: &str, l: &[(usize, &str, &str, bool)]| rank(t, l).into_iter().map(|r| r.0).collect::<Vec<_>>();
        assert_eq!(rank(phishing, &logins), vec![0]);
        // the real site gives the same title: a title cannot tell them apart
        assert_eq!(rank("PayPal: Log in – paypal.com – Google Chrome", &logins), vec![0]);
        // several or none: as before
        assert_eq!(rank("Bank and PayPal - paypal.com", &logins), vec![0, 1]);
        assert_eq!(rank("Untitled - Notepad", &logins), Vec::<usize>::new());
    }

    /// The browser's name, a common word, or half of an address is no reason to choose a login already.
    #[test]
    fn a_login_that_does_not_fit_is_not_chosen() {
        use crate::vault::{Entry, Kind};
        let all = [
            ("Google", "https://accounts.google.com"),
            ("GitHub", "https://github.com/login"),
            ("Shop login", "https://buy.test"),
            ("Banco", "https://bank.com.br"),
            ("Edge", ""),
            ("Work", "https://intra.example.co.uk"),
            ("銀行", ""),
            ("Router", "http://192.168.1.1"),
        ];
        let es: Vec<Entry> =
            all.iter().map(|(t, u)| Entry { title: t.to_string(), url: u.to_string(), password: "pw".into(), ..Entry::new(Kind::Login) }).collect();
        let logins: Vec<(usize, &str, &str, bool)> = es.iter().enumerate().map(|(i, e)| (i, e.title.as_str(), e.url.as_str(), false)).collect();
        let chosen = |title: &str| pick_list(&rank(title, &logins), &es).1.map(|id| es.iter().find(|e| e.id == id).unwrap().title.as_str());
        for t in [
            "Ma banque - Google Chrome",
            "Shop: log in - Google Chrome",
            "Welcome to forum.com - Mozilla Firefox",
            "New tab - Personal - Microsoft\u{200b} Edge",
            "Google Chrome",
            "Our work - Brave",
            "GitHubber - Google Chrome",
            "Settings",
            "1921 and 168 more",
        ] {
            assert_eq!(chosen(t), None, "{t}");
        }
        for (t, want) in [
            ("GitHub - Google Chrome", "GitHub"),
            ("Sign in to GitHub · GitHub — Mozilla Firefox Private Browsing", "GitHub"),
            ("Sign in - Google Accounts - Google Chrome", "Google"),
            ("Bank - Google Chrome (Incognito)", "Banco"),
            ("login.bank.com.br - Vivaldi", "Banco"),
            ("Example: Sign in - Personal - Microsoft\u{200b} Edge", "Work"),
            ("みんなの銀行へようこそ - Google Chrome", "銀行"),
            ("192.168.1.1 - Google Chrome", "Router"),
        ] {
            assert_eq!(chosen(t), Some(want), "{t}");
        }
        // a longer address that only looks like the login's
        assert!(score("github.com.evil.test - Google Chrome", "", "https://github.com") < 10);
        assert!(score("my-github.com - Google Chrome", "", "https://github.com") < 10);
    }

    /// No login fits the window: all are listed, none is chosen (Enter alone types nothing). Some fit: the best is
    /// chosen, so Enter types it.
    #[test]
    fn nothing_chosen_when_nothing_fits() {
        use crate::vault::{Entry, Kind};
        let mut es = Vec::new();
        for (t, u, k) in [("PayPal", "https://www.paypal.com", Kind::Login), ("Bank", "https://bank.example", Kind::Login), ("Wifi", "", Kind::Note)] {
            let mut e = Entry::new(k);
            e.title = t.into();
            e.url = u.into();
            e.password = "pw".into();
            es.push(e);
        }
        let logins: Vec<(usize, &str, &str, bool)> =
            es.iter().enumerate().filter(|(_, e)| e.kind == Kind::Login).map(|(i, e)| (i, e.title.as_str(), e.url.as_str(), false)).collect();
        let (ids, chosen) = pick_list(&rank("Untitled - Notepad", &logins), &es);
        assert_eq!((ids.len(), chosen), (2, None));
        let (ids, chosen) = pick_list(&rank("Log in – paypal.com", &logins), &es);
        assert_eq!(chosen.as_deref(), Some(es[0].id.as_str()));
        assert_eq!(ids, vec![es[0].id.clone()]);
    }
}
