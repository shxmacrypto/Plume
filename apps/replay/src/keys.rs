//! The key that saves a clip. Windows is asked for it (RegisterHotKey: no keyboard hook, Plume Replay never sees the
//! other keys, except in its settings while the person chooses one). When another program already has it, or for a
//! button of the mouse, its state is read forty times a second instead, and only while a game is kept or a question is asked.

use crate::i18n::tr;
use plume_ui::window::altgr_character;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::{
        Input::KeyboardAndMouse::*,
        WindowsAndMessaging::{PostMessageW, WM_HOTKEY},
    },
};

/// The identifiers of the key for Windows (WM_HOTKEY): the first one, and the same key while Ctrl or Shift is held too
/// (a player who runs holds Shift).
pub const IDS: std::ops::Range<i32> = 1..9;

/// The Print Screen key.
pub const PRINT: u16 = 0x2C;

/// The buttons of the mouse that may be the key (the left and the right one may not).
pub const MIDDLE: u16 = 0x04;
pub const BACK: u16 = 0x05;
pub const FORWARD: u16 = 0x06;

/// Between two readings of a key that Windows does not give. A press lasts 60 ms or more.
const EVERY: Duration = Duration::from_millis(25);
/// Before a key that another program has is asked for again.
const AGAIN: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hotkey {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub win: bool,
    pub vk: u16,
}

/// A key's name, as saved.
pub fn key_name(vk: u16) -> Option<String> {
    Some(match vk {
        MIDDLE => "MouseMiddle".into(),
        BACK => "Mouse4".into(),
        FORWARD => "Mouse5".into(),
        0x30..=0x39 | 0x41..=0x5A => (vk as u8 as char).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x60..=0x69 => format!("Num{}", vk - 0x60),
        0x6A => "NumMultiply".into(),
        0x6B => "NumPlus".into(),
        0x6D => "NumMinus".into(),
        0x6E => "NumDecimal".into(),
        0x6F => "NumDivide".into(),
        0x20 => "Space".into(),
        PRINT => "PrintScreen".into(),
        0x2D => "Insert".into(),
        0x24 => "Home".into(),
        0x23 => "End".into(),
        0x21 => "PageUp".into(),
        0x22 => "PageDown".into(),
        0x13 => "Pause".into(),
        0x91 => "ScrollLock".into(),
        // the keys whose sign changes with the keyboard keep a neutral name
        0xBA..=0xC0 | 0xDB..=0xDF | 0xE2 => format!("Key{vk:02X}"),
        _ => return None,
    })
}

fn key_of(name: &str) -> Option<u16> {
    (0u16..=0xFF).find(|vk| key_name(*vk).is_some_and(|k| k.eq_ignore_ascii_case(name)))
}

/// The name shown for a key: in words, and for the signs what is printed on this keyboard ("²", "é").
fn shown(vk: u16) -> String {
    match vk {
        MIDDLE => tr("Middle mouse button").into(),
        BACK => tr("Mouse button 4").into(),
        FORWARD => tr("Mouse button 5").into(),
        0x60..=0x69 => format!("Num {}", vk - 0x60),
        0x6A => "Num *".into(),
        0x6B => "Num +".into(),
        0x6D => "Num -".into(),
        0x6E => "Num .".into(),
        0x6F => "Num /".into(),
        0x20 => tr("Space").into(),
        PRINT => tr("Print Screen").into(),
        0x2D => tr("Insert").into(),
        0x24 => tr("Home").into(),
        0x23 => key_word(tr("End (key)")),
        0x21 => tr("Page Up").into(),
        0x22 => tr("Page Down").into(),
        0x13 => key_word(tr("Pause (key)")),
        0x91 => tr("Scroll Lock").into(),
        0xBA..=0xC0 | 0xDB..=0xDF | 0xE2 => printed(vk).unwrap_or_else(|| key_name(vk).unwrap_or_default()),
        _ => key_name(vk).unwrap_or_default(),
    }
}

/// "End (key)": the same English word is something else on a page, and other languages do not say it the same way.
fn key_word(s: &str) -> String {
    s.trim_end_matches(" (key)").into()
}

/// What Windows says is printed on a key of this keyboard.
fn printed(vk: u16) -> Option<String> {
    let mut buf = [0u16; 32];
    let n = unsafe {
        let scan = MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC);
        GetKeyNameTextW((scan << 16) as i32, &mut buf)
    };
    (n > 0).then(|| String::from_utf16_lossy(&buf[..n as usize]))
}

/// What was typed (or clicked: [`MIDDLE`], [`BACK`], [`FORWARD`]) to be the key. None: a modifier alone, or a key that
/// may not be used.
pub fn typed(vk: u16, ctrl: bool, shift: bool, alt: bool, win: bool) -> Option<Hotkey> {
    // (the kit tells AltGr as Alt alone)
    let ctrl = ctrl || alt && unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
    let h = Hotkey { ctrl, shift, alt, win, vk };
    // Alt+F4 closes the windows of every program: it was not meant to be the key
    let closes = vk == 0x73 && alt && !ctrl && !win;
    (h.valid() && !closes && !h.writes()).then_some(h)
}

impl Hotkey {
    /// "Win+Alt+S", "F9", "Mouse4". None: it may not be used (see [`Hotkey::valid`]).
    pub fn parse(s: &str) -> Option<Hotkey> {
        let mut h = Hotkey::default();
        let parts: Vec<&str> = s.split('+').map(str::trim).filter(|p| !p.is_empty()).collect();
        let (key, mods) = parts.split_last()?;
        for m in mods {
            match m.to_lowercase().as_str() {
                "ctrl" | "control" => h.ctrl = true,
                "shift" => h.shift = true,
                "alt" => h.alt = true,
                "win" | "windows" => h.win = true,
                _ => return None,
            }
        }
        h.vk = key_of(key)?;
        h.valid().then_some(h)
    }

    /// With Ctrl, Alt or Win: any key. Alone, or with Shift: only one that is not pressed all the time in a game nor in a
    /// text (F12 is kept by Windows for the debuggers).
    pub fn valid(&self) -> bool {
        let alone = matches!(self.vk, 0x70..=0x7A | 0x7C..=0x87 | 0x21..=0x24 | PRINT | 0x2D | 0x13 | 0x91 | 0x60..=0x6F | MIDDLE | BACK | FORWARD);
        (self.global() || alone) && key_name(self.vk).is_some()
    }

    /// With Ctrl, Alt or Win it is taken all the time; without, other programs need it when no game is kept.
    fn global(&self) -> bool {
        self.ctrl || self.alt || self.win
    }

    fn mouse(&self) -> bool {
        matches!(self.vk, MIDDLE | BACK | FORWARD)
    }

    /// AltGr writes a character with it on one of the person's keyboards ("€"): taken, nobody could write it any more.
    fn writes(&self) -> bool {
        self.ctrl && self.alt && !self.win && altgr_character(self.vk, self.shift).is_some()
    }

    /// While this is the key, these keys held are a press of it: Ctrl and Shift may be held for the game. So may
    /// anything with a button of the mouse, which has no other use with Alt.
    fn fits(&self, ctrl: bool, shift: bool, alt: bool, win: bool) -> bool {
        let more = (ctrl || !self.ctrl) && (shift || !self.shift);
        more && if self.mouse() { (alt || !self.alt) && (win || !self.win) } else { alt == self.alt && win == self.win }
    }

    fn with(&self, key: &str) -> String {
        let mut s = String::new();
        for (on, n) in [(self.win, "Win+"), (self.ctrl, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+")] {
            if on {
                s.push_str(n);
            }
        }
        s + key
    }

    /// As it is saved.
    pub fn code(&self) -> String {
        self.with(&key_name(self.vk).unwrap_or_default())
    }

    /// As it is shown.
    pub fn label(&self) -> String {
        self.with(&shown(self.vk))
    }

    /// Asks Windows for it. False: another program has it.
    fn register(&self, hwnd: HWND, id: i32) -> bool {
        let mut m = MOD_NOREPEAT;
        for (on, f) in [(self.ctrl, MOD_CONTROL), (self.shift, MOD_SHIFT), (self.alt, MOD_ALT), (self.win, MOD_WIN)] {
            if on {
                m |= f;
            }
        }
        unsafe { RegisterHotKey(Some(hwnd), id, m, self.vk as u32) }.is_ok()
    }
}

fn unregister(hwnd: HWND, id: i32) {
    unsafe {
        let _ = UnregisterHotKey(Some(hwnd), id);
    }
}

/// How the key is held.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Held {
    /// No key is chosen.
    #[default]
    None,
    /// Windows gives it to Plume Replay (or it is a button of the mouse, which every program sees).
    Yes,
    /// Another program has it: it is read while a game is kept or a question is asked, and the other program answers to it too.
    Shared,
}

/// What Windows is asked for: the key itself first, with the first identifier; then, while a game is kept, the same key
/// with Ctrl, Shift or both held too.
fn wanted(key: &Hotkey, game: bool) -> Vec<(i32, Hotkey)> {
    if key.mouse() || !game && !key.global() {
        return Vec::new();
    }
    let mut all = vec![(IDS.start, *key)];
    if game {
        for (i, (ctrl, shift)) in [(false, true), (true, false), (true, true)].into_iter().enumerate() {
            let more = Hotkey { ctrl: key.ctrl || ctrl, shift: key.shift || shift, ..*key };
            if all.iter().all(|(_, k)| *k != more) && !more.writes() {
                all.push((IDS.start + 1 + i as i32, more));
            }
        }
    }
    all
}

pub struct Keys {
    hwnd: HWND,
    key: Option<Hotkey>,
    game: bool,
    rest: bool,
    /// What Windows gives today.
    taken: Vec<(i32, Hotkey)>,
    /// Another program has the key itself.
    refused: bool,
    asked: Instant,
    reader: Option<Reader>,
}

impl Keys {
    /// The presses come to this window as WM_HOTKEY, with one of [`IDS`].
    pub fn new(hwnd: HWND) -> Keys {
        Keys { hwnd, key: None, game: false, rest: false, taken: Vec::new(), refused: false, asked: Instant::now(), reader: None }
    }

    /// Takes this key instead of the one before.
    pub fn set(&mut self, key: Option<Hotkey>) -> Held {
        if key != self.key {
            self.reader = None;
            self.key = key;
        }
        self.refused = false;
        self.take();
        // a key that is not taken yet (no game is kept, or one is being typed): is it free?
        if let Some(k) = self.key.filter(|k| !k.mouse() && !off_for_test())
            && self.taken.is_empty()
            && !self.refused
        {
            self.refused = !k.register(self.hwnd, IDS.start);
            if !self.refused {
                unregister(self.hwnd, IDS.start);
            }
        }
        self.held()
    }

    pub fn held(&self) -> Held {
        match self.key {
            None => Held::None,
            Some(_) if self.refused => Held::Shared,
            Some(_) => Held::Yes,
        }
    }

    /// A game is kept from now on, or no longer. Asked often: a key that another program has is asked for again.
    pub fn game(&mut self, on: bool) {
        if on != self.game || on && self.refused && self.asked.elapsed() > AGAIN {
            self.game = on;
            self.take();
        }
    }

    /// Tests: a key alone is taken now.
    #[cfg(feature = "test-hook")]
    pub fn on(&self) -> bool {
        self.game
    }

    /// Nothing answers while another key is being typed (`true`), then all is as before.
    pub fn rest(&mut self, on: bool) {
        if on != self.rest {
            self.rest = on;
            self.take();
        }
    }

    /// Gives back what is no longer wanted, asks for what is.
    fn take(&mut self) {
        let on = !self.rest && !off_for_test();
        let want = self.key.filter(|_| on).map(|k| wanted(&k, self.game)).unwrap_or_default();
        let hwnd = self.hwnd;
        self.taken.retain(|t| {
            let keep = want.contains(t);
            if !keep {
                unregister(hwnd, t.0);
            }
            keep
        });
        for w in &want {
            if self.taken.contains(w) {
                continue;
            }
            let ok = w.1.register(hwnd, w.0);
            if ok {
                self.taken.push(*w);
            }
            if w.0 == IDS.start {
                self.refused = !ok;
                self.asked = Instant::now();
            }
        }
        // what Windows does not give is read, for the time of a game
        let read = self.key.filter(|k| on && self.game && (k.mouse() || self.refused));
        match read {
            None => self.reader = None,
            Some(k) if self.reader.is_none() => self.reader = Reader::start(hwnd, k),
            _ => {}
        }
    }
}

impl Drop for Keys {
    fn drop(&mut self) {
        self.set(None);
    }
}

/// A thread that reads the state of the key; dropped, it has ended.
struct Reader {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Reader {
    fn start(hwnd: HWND, key: Hotkey) -> Option<Reader> {
        let to = hwnd.0 as isize;
        // (0 when a program run as administrator is in front: Windows hides the keys from the others)
        let state = |vk: u16| unsafe { GetAsyncKeyState(vk as i32) };
        Reader::with(key, state, move || unsafe {
            let _ = PostMessageW(Some(HWND(to as _)), WM_HOTKEY, WPARAM(IDS.start as usize), LPARAM(0));
        })
    }

    fn with(key: Hotkey, state: impl Fn(u16) -> i16 + Send + 'static, tell: impl Fn() + Send + 'static) -> Option<Reader> {
        let stop = Arc::new(AtomicBool::new(false));
        let end = stop.clone();
        let read = move || {
            let mut press = Press::new(state(key.vk));
            let down = |vk: VIRTUAL_KEY| state(vk.0) < 0;
            loop {
                thread::park_timeout(EVERY);
                if end.load(Relaxed) {
                    return;
                }
                if press.now(state(key.vk)) && key.fits(down(VK_CONTROL), down(VK_SHIFT), down(VK_MENU), down(VK_LWIN) || down(VK_RWIN)) {
                    tell();
                }
            }
        };
        let thread = thread::Builder::new().name("key".into()).spawn(read).ok()?;
        Some(Reader { stop, thread: Some(thread) })
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        if let Some(t) = self.thread.take() {
            t.thread().unpark();
            let _ = t.join();
        }
    }
}

/// Tells the moment of a press from the states of a key (GetAsyncKeyState).
struct Press {
    down: bool,
}

impl Press {
    /// A key already down is not a press.
    fn new(state: i16) -> Press {
        Press { down: state < 0 }
    }

    fn now(&mut self, state: i16) -> bool {
        // the low bit: it was pressed since the last reading, even if it is up again (a very short press)
        let was = std::mem::replace(&mut self.down, state < 0);
        !was && (state < 0 || state & 1 != 0)
    }
}

/// Tests take no key of the PC (PLUME_REPLAY_KEYS=none, test builds).
pub fn off_for_test() -> bool {
    cfg!(feature = "test-hook") && std::env::var("PLUME_REPLAY_KEYS").is_ok_and(|v| v.eq_ignore_ascii_case("none"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    fn key(s: &str) -> Hotkey {
        Hotkey::parse(s).unwrap_or_else(|| panic!("{s}"))
    }

    #[test]
    fn what_a_key_may_be() {
        let h = key("alt + f8");
        assert!(h.alt && !h.ctrl && !h.shift && !h.win && h.vk == 0x77);
        assert_eq!((h.code().as_str(), h.label().as_str()), ("Alt+F8", "Alt+F8"));
        for good in ["F9", "Shift+F1", "F24", "Insert", "Home", "End", "PageUp", "PageDown", "Pause", "PrintScreen", "ScrollLock", "Num0", "NumPlus"] {
            assert_eq!(key(good).code(), good);
        }
        for good in ["Mouse4", "Mouse5", "MouseMiddle", "Ctrl+Mouse4", "Ctrl+Alt+S", "Win+1", "Alt+Space", "Ctrl+F12"] {
            assert_eq!(key(good).code(), good);
        }
        for bad in ["", "S", "5", "Space", "Shift+S", "F12", "Shift+F12", "KeyBA", "Hyper+S", "Ctrl+", "Ctrl+Nope", "Mouse1", "F25"] {
            assert!(Hotkey::parse(bad).is_none(), "{bad}");
        }
        // every key that has a name comes back from it, and is shown
        for vk in 0..=0xFFu16 {
            if key_name(vk).is_some() {
                let h = Hotkey { ctrl: true, vk, ..Default::default() };
                assert_eq!(Hotkey::parse(&h.code()), Some(h));
                assert!(h.label().len() > "Ctrl+".len(), "{vk:02X}");
            }
        }
    }

    #[test]
    fn what_is_typed() {
        assert_eq!(typed(0x77, false, false, true, false), Some(key("Alt+F8")));
        assert_eq!(typed(0x78, false, true, false, false), Some(key("Shift+F9")));
        assert_eq!(typed(BACK, false, false, false, false), Some(key("Mouse4")));
        // a modifier alone, a letter alone, F12, Escape, Alt+F4, the left button
        for (vk, alt) in [(0x10, false), (0xA4, true), (0x5B, false), (0x41, false), (0x7B, false), (0x1B, true), (0x73, true), (0x01, true)] {
            assert_eq!(typed(vk, false, false, alt, false), None, "{vk:02X}");
        }
    }

    #[test]
    fn what_windows_is_asked_for() {
        let codes = |k: &str, game| wanted(&key(k), game).iter().map(|(_, h)| h.code()).collect::<Vec<_>>();
        assert_eq!(codes("Alt+F8", false), ["Alt+F8"]);
        assert_eq!(codes("Alt+F8", true), ["Alt+F8", "Alt+Shift+F8", "Ctrl+Alt+F8", "Ctrl+Alt+Shift+F8"]);
        assert!(codes("F9", false).is_empty(), "a key alone is left to the other programs");
        assert_eq!(codes("F9", true), ["F9", "Shift+F9", "Ctrl+F9", "Ctrl+Shift+F9"]);
        assert_eq!(codes("Ctrl+Shift+F9", true), ["Ctrl+Shift+F9"], "never the same twice");
        assert!(codes("Mouse4", true).is_empty());
        let ids: Vec<i32> = wanted(&key("Ctrl+F9"), true).iter().map(|w| w.0).collect();
        assert!(ids[0] == IDS.start && ids.iter().all(|i| IDS.contains(i)) && ids.len() == 2 && ids[0] != ids[1]);
    }

    #[test]
    fn one_press_is_told_once() {
        let mut p = Press::new(-32768);
        let told: Vec<bool> = [-32767, -32768, 0, -32767, -32767, 0, 0, 1, 0].map(|s| p.now(s)).to_vec();
        // held at the start: no press; then a real one, held; then one so short that it is up again
        assert_eq!(told, [false, false, false, true, false, false, false, true, false]);
        assert!(!Press::new(1).now(0), "a press from before the first reading is not one");
    }

    #[test]
    fn what_is_held_with_it() {
        let (alone, alt, mouse) = (key("F9"), key("Alt+F8"), key("Mouse5"));
        assert!(alone.fits(false, true, false, false) && alone.fits(true, true, false, false), "a player who runs");
        assert!(!alone.fits(false, false, true, false), "Alt+F9 is another key");
        assert!(alt.fits(false, false, true, false) && !alt.fits(false, false, false, false));
        assert!(mouse.fits(false, false, true, false) && !key("Ctrl+Mouse5").fits(false, true, false, false));
    }

    #[test]
    fn the_thread_reads_then_ends() {
        let (down, told) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
        let (d, n) = (down.clone(), told.clone());
        let r = Reader::with(
            key("Mouse4"),
            move |vk| if vk == BACK && d.load(Relaxed) { -32768 } else { 0 },
            move || {
                n.fetch_add(1, Relaxed);
            },
        );
        let wait = |n: usize| {
            (0..200).any(|_| {
                thread::sleep(Duration::from_millis(5));
                told.load(Relaxed) == n
            })
        };
        thread::sleep(EVERY * 4);
        down.store(true, Relaxed);
        assert!(wait(1));
        thread::sleep(EVERY * 4);
        assert_eq!(told.load(Relaxed), 1, "held is not pressed again");
        let t = Instant::now();
        drop(r);
        assert!(t.elapsed() < Duration::from_millis(500));
        assert_eq!(Arc::strong_count(&told), 1, "the thread is gone");
    }

    /// Real keys of Windows (only Ctrl+Alt+Shift+Win+F24): to be run on the invisible desktop, `--ignored`.
    #[test]
    #[ignore = "asks Windows for a real key"]
    fn windows_gives_the_key() {
        use windows::{
            Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE},
            core::w,
        };
        let window =
            || unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), None, WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None) }.unwrap();
        let (one, two) = (window(), window());
        let k = Some(key("Ctrl+Alt+Shift+Win+F24"));
        let (mut a, mut b) = (Keys::new(one), Keys::new(two));
        assert_eq!((a.set(k), a.taken.len()), (Held::Yes, 1));
        assert_eq!((b.set(k), b.taken.len(), b.reader.is_none()), (Held::Shared, 0, true), "the other one has it, no game: no thread");
        b.game(true);
        assert!(b.reader.is_some(), "read for the time of a game");
        b.rest(true);
        assert!(b.reader.is_none());
        b.rest(false);
        assert!(b.reader.is_some());
        a.rest(true);
        b.asked -= AGAIN * 2;
        b.game(true);
        assert_eq!((b.held(), b.taken.len(), b.reader.is_none()), (Held::Yes, 1, true), "it was given back: taken again");
        a.rest(false);
        assert_eq!(a.held(), Held::Shared);
        drop(b);
        assert_eq!(a.set(k), Held::Yes, "dropped, all is given back");
        a.rest(true);
        assert_eq!((a.set(k), a.taken.len()), (Held::Yes, 0), "it is known to be free without being taken");
        assert_eq!(a.set(None), Held::None);
        drop(a);
        unsafe {
            let _ = DestroyWindow(one);
            let _ = DestroyWindow(two);
        }
    }
}
