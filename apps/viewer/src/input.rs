//! What the viewer does, played on this PC: mouse, wheel, keys, and text typed on a phone (as characters). A key is
//! played by its place, like a keyboard plugged in here; when the layout of this PC has another character at that place
//! than the one the viewer typed, the character itself is typed, so what is typed there is what arrives here. Windows refuses this for windows
//! of programs run as administrator (UAC), unless Plume Viewer itself runs as administrator.

use crate::capture::Geom;
use serde_json::Value;
use std::collections::BTreeMap;
use windows::Win32::UI::{
    Input::KeyboardAndMouse::*,
    WindowsAndMessaging::{
        GetForegroundWindow, GetSystemMetrics, GetWindowThreadProcessId, MSG, PM_NOREMOVE, PeekMessageW, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_SWAPBUTTON,
        SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    },
};

/// A key's place on the keyboard: its scan code (set 1), and whether it is one of the "extended" ones.
type Place = (u16, bool);

/// KeyboardEvent.code → the place of that key. A place, not a letter: the layout of this PC says what it types, as for
/// a keyboard plugged in here.
pub fn place_of(code: &str) -> Option<Place> {
    if let Some(n) = code.strip_prefix('F').and_then(|n| n.parse::<u16>().ok()) {
        return match n {
            1..=10 => Some((0x3b + n - 1, false)),
            11 | 12 => Some((0x57 + n - 11, false)),
            13..=23 => Some((0x64 + n - 13, false)),
            24 => Some((0x76, false)),
            _ => None,
        };
    }
    Some(match code {
        "Escape" => (0x01, false),
        "Digit1" => (0x02, false),
        "Digit2" => (0x03, false),
        "Digit3" => (0x04, false),
        "Digit4" => (0x05, false),
        "Digit5" => (0x06, false),
        "Digit6" => (0x07, false),
        "Digit7" => (0x08, false),
        "Digit8" => (0x09, false),
        "Digit9" => (0x0a, false),
        "Digit0" => (0x0b, false),
        "Minus" => (0x0c, false),
        "Equal" => (0x0d, false),
        "Backspace" => (0x0e, false),
        "Tab" => (0x0f, false),
        "KeyQ" => (0x10, false),
        "KeyW" => (0x11, false),
        "KeyE" => (0x12, false),
        "KeyR" => (0x13, false),
        "KeyT" => (0x14, false),
        "KeyY" => (0x15, false),
        "KeyU" => (0x16, false),
        "KeyI" => (0x17, false),
        "KeyO" => (0x18, false),
        "KeyP" => (0x19, false),
        "BracketLeft" => (0x1a, false),
        "BracketRight" => (0x1b, false),
        "Enter" => (0x1c, false),
        "ControlLeft" => (0x1d, false),
        "KeyA" => (0x1e, false),
        "KeyS" => (0x1f, false),
        "KeyD" => (0x20, false),
        "KeyF" => (0x21, false),
        "KeyG" => (0x22, false),
        "KeyH" => (0x23, false),
        "KeyJ" => (0x24, false),
        "KeyK" => (0x25, false),
        "KeyL" => (0x26, false),
        "Semicolon" => (0x27, false),
        "Quote" => (0x28, false),
        "Backquote" => (0x29, false),
        "ShiftLeft" => (0x2a, false),
        "Backslash" => (0x2b, false),
        "KeyZ" => (0x2c, false),
        "KeyX" => (0x2d, false),
        "KeyC" => (0x2e, false),
        "KeyV" => (0x2f, false),
        "KeyB" => (0x30, false),
        "KeyN" => (0x31, false),
        "KeyM" => (0x32, false),
        "Comma" => (0x33, false),
        "Period" => (0x34, false),
        "Slash" => (0x35, false),
        "ShiftRight" => (0x36, false),
        "NumpadMultiply" => (0x37, false),
        "AltLeft" => (0x38, false),
        "Space" => (0x39, false),
        "CapsLock" => (0x3a, false),
        "NumLock" => (0x45, true),
        "ScrollLock" => (0x46, false),
        "NumpadSubtract" => (0x4a, false),
        "NumpadAdd" => (0x4e, false),
        "IntlBackslash" => (0x56, false),
        "NumpadEqual" => (0x59, false),
        "KanaMode" => (0x70, false),
        "IntlRo" => (0x73, false),
        "Convert" => (0x79, false),
        "NonConvert" => (0x7b, false),
        "IntlYen" => (0x7d, false),
        "NumpadComma" => (0x7e, false),
        "NumpadEnter" => (0x1c, true),
        "ControlRight" => (0x1d, true),
        "NumpadDivide" => (0x35, true),
        "PrintScreen" => (0x37, true),
        "AltRight" => (0x38, true),
        "Home" => (0x47, true),
        "ArrowUp" => (0x48, true),
        "PageUp" => (0x49, true),
        "ArrowLeft" => (0x4b, true),
        "ArrowRight" => (0x4d, true),
        "End" => (0x4f, true),
        "ArrowDown" => (0x50, true),
        "PageDown" => (0x51, true),
        "Insert" => (0x52, true),
        "Delete" => (0x53, true),
        "MetaLeft" | "OSLeft" => (0x5b, true),
        "MetaRight" | "OSRight" => (0x5c, true),
        "ContextMenu" => (0x5d, true),
        _ => return None,
    })
}

/// The keys pressed by their meaning, not their place: the number pad (what it does depends on the viewer's Num Lock,
/// which `key`, KeyboardEvent.key, tells), Pause (its scan code is a sequence) and the media keys.
fn vk_of(code: &str, key: &str) -> Option<(VIRTUAL_KEY, bool)> {
    if let Some(rest) = code.strip_prefix("Numpad") {
        let nav = match key {
            "Home" => Some(VK_HOME),
            "End" => Some(VK_END),
            "PageUp" => Some(VK_PRIOR),
            "PageDown" => Some(VK_NEXT),
            "ArrowLeft" => Some(VK_LEFT),
            "ArrowRight" => Some(VK_RIGHT),
            "ArrowUp" => Some(VK_UP),
            "ArrowDown" => Some(VK_DOWN),
            "Insert" => Some(VK_INSERT),
            "Delete" => Some(VK_DELETE),
            "Clear" => Some(VK_CLEAR),
            _ => None,
        };
        return match rest.as_bytes() {
            [d] if d.is_ascii_digit() => Some((nav.unwrap_or(VIRTUAL_KEY(VK_NUMPAD0.0 + (d - b'0') as u16)), false)),
            b"Decimal" => Some((nav.unwrap_or(VK_DECIMAL), false)),
            _ => None,
        };
    }
    Some(match code {
        "Pause" => (VK_PAUSE, false),
        "AudioVolumeMute" => (VK_VOLUME_MUTE, true),
        "AudioVolumeDown" => (VK_VOLUME_DOWN, true),
        "AudioVolumeUp" => (VK_VOLUME_UP, true),
        "MediaPlayPause" => (VK_MEDIA_PLAY_PAUSE, true),
        "MediaTrackNext" => (VK_MEDIA_NEXT_TRACK, true),
        "MediaTrackPrevious" => (VK_MEDIA_PREV_TRACK, true),
        _ => return None,
    })
}

/// The modifiers down on this PC, for what a place types.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    /// AltGr, or Ctrl and Alt together (the same to Windows).
    pub altgr: bool,
}

/// What a place types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Types {
    Char(char),
    /// An accent that waits for the next letter.
    Dead,
    Nothing,
}

/// The keyboard layout in use on this PC (the tests bring their own).
pub trait Layout {
    fn types(&self, place: Place, m: Mods) -> Types;
    /// The key that types `c` with no modifier.
    fn place_typing(&self, c: char) -> Option<Place>;
}

/// The layout of the window in front (each window has its own on Windows).
struct Windows(HKL);

impl Windows {
    fn now() -> Windows {
        unsafe {
            // (this thread has no window: looking at its queue brings its copy of Caps Lock up to date)
            let mut msg = MSG::default();
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
            Windows(GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None)))
        }
    }
}

impl Layout for Windows {
    fn types(&self, (scan, ext): Place, m: Mods) -> Types {
        let mut state = [0u8; 256];
        unsafe {
            if m.shift {
                state[VK_SHIFT.0 as usize] = 0x80;
            }
            if m.altgr {
                state[VK_CONTROL.0 as usize] = 0x80;
                state[VK_MENU.0 as usize] = 0x80;
            }
            state[VK_CAPITAL.0 as usize] = (GetKeyState(VK_CAPITAL.0 as i32) & 1) as u8;
            let vk = MapVirtualKeyExW(if ext { 0xe000 | scan as u32 } else { scan as u32 }, MAPVK_VSC_TO_VK_EX, Some(self.0));
            let mut buf = [0u16; 8];
            // 4: the keyboard's state (a waiting accent) is left alone
            match ToUnicodeEx(vk, scan as u32, &state, &mut buf, 4, Some(self.0)) {
                n if n < 0 => Types::Dead,
                n if n > 0 => {
                    let mut it = char::decode_utf16(buf[..n as usize].iter().copied());
                    match (it.next(), it.next()) {
                        (Some(Ok(c)), None) => Types::Char(c),
                        _ => Types::Nothing,
                    }
                }
                _ => Types::Nothing,
            }
        }
    }

    fn place_typing(&self, c: char) -> Option<Place> {
        let mut u = [0u16; 2];
        if c.encode_utf16(&mut u).len() != 1 {
            return None;
        }
        unsafe {
            let r = VkKeyScanExW(u[0], self.0);
            // the high byte: the modifiers it needs (-1: this layout does not type it)
            if r == -1 || r >> 8 != 0 {
                return None;
            }
            match MapVirtualKeyExW((r & 0xff) as u32, MAPVK_VK_TO_VSC_EX, Some(self.0)) {
                0 => None,
                s => Some(((s & 0xff) as u16, s >> 8 == 0xe0)),
            }
        }
    }
}

/// How a key of the viewer is played here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Press {
    /// By its place: same layout on both sides, dead keys, games.
    Place(Place),
    Vk(u16, bool),
    /// As a character: this PC's layout has something else at that place (or no such key).
    Text(char),
    Nothing,
}

/// What a key of the viewer means here. `code`: its place there; `key`: what it typed there; `types`: it was meant to
/// type a character (Some), or a shortcut (Some(false)); None: a viewer page older than this rule, which gives no hint.
fn plan(code: &str, key: &str, types: Option<bool>, m: Mods, after_dead: bool, l: &dyn Layout) -> Press {
    if let Some((vk, ext)) = vk_of(code, key) {
        return Press::Vk(vk.0, ext);
    }
    let place = place_of(code);
    let by_place = place.map_or(Press::Nothing, Press::Place);
    let mut chars = key.chars();
    let one = match (chars.next(), chars.next()) {
        (Some(c), None) => Some(c),
        _ => None,
    };
    match (one, types) {
        (_, None) => by_place,
        (Some(c), Some(true)) => match place {
            // the accent typed just before waits here for the letter of this key
            Some(_) if after_dead => by_place,
            Some(p) if l.types(p, m) == Types::Char(c) => by_place,
            _ => Press::Text(c),
        },
        (Some(c), Some(false)) => {
            // Ctrl+C is the C of this PC's layout, wherever it is
            let c = c.to_lowercase().next().unwrap_or(c);
            match place {
                Some(p) if l.types(p, Mods::default()) == Types::Char(c) => by_place,
                _ => match l.place_typing(c) {
                    Some(p) => Press::Place(p),
                    None if c.is_ascii_alphanumeric() => Press::Vk(c.to_ascii_uppercase() as u16, false),
                    None => by_place,
                },
            }
        }
        (None, _) if key == "Dead" => match place {
            Some(p) if l.types(p, m) == Types::Dead => by_place,
            _ => Press::Nothing,
        },
        (None, _) => by_place,
    }
}

/// Plays the viewer's input. Keeps the keys and buttons held, to release them at the end of the session.
pub struct Injector {
    /// The keys held: their name on the viewer's side, and how each was pressed here (released the same way).
    keys: BTreeMap<String, Press>,
    /// The key before was an accent that waits for its letter.
    after_dead: bool,
    /// The buttons held, and whether left and right were swapped in Windows when each was pressed.
    buttons: BTreeMap<u8, bool>,
    /// Tests: what would be played is written here instead (the user's mouse and keyboard are left alone).
    #[cfg(feature = "test-hook")]
    fake: Option<std::path::PathBuf>,
}

fn mouse(dx: i32, dy: i32, data: i32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dy, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: 0 } } }
}

fn key(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 } } }
}

/// Which side button (XBUTTON1, XBUTTON2) `b` is; 0 for the three others.
fn side(b: u8) -> i32 {
    if (3..=4).contains(&b) { b as i32 - 2 } else { 0 }
}

/// The viewer's button `b` (0: the main one, 1: the middle, 2: the other, 3 and 4: the sides) as Windows takes it.
/// `swapped`: the main button of this PC is the right one. Windows swaps what is played, as for a real mouse: the main
/// button is then the right one here too.
fn button(b: u8, down: bool, swapped: bool) -> Option<MOUSE_EVENT_FLAGS> {
    let b = match b {
        0 | 2 if swapped => 2 - b,
        _ => b,
    };
    Some(match (b, down) {
        (0, true) => MOUSEEVENTF_LEFTDOWN,
        (0, false) => MOUSEEVENTF_LEFTUP,
        (1, true) => MOUSEEVENTF_MIDDLEDOWN,
        (1, false) => MOUSEEVENTF_MIDDLEUP,
        (2, true) => MOUSEEVENTF_RIGHTDOWN,
        (2, false) => MOUSEEVENTF_RIGHTUP,
        (3 | 4, true) => MOUSEEVENTF_XDOWN,
        (3 | 4, false) => MOUSEEVENTF_XUP,
        _ => return None,
    })
}

/// A character typed as it is, whatever the layout.
fn typed(c: char) -> Vec<INPUT> {
    if c == '\n' || c == '\r' {
        return vec![key(VK_RETURN.0, 0x1c, KEYBD_EVENT_FLAGS(0)), key(VK_RETURN.0, 0x1c, KEYEVENTF_KEYUP)];
    }
    let mut buf = [0u16; 2];
    c.encode_utf16(&mut buf).iter().flat_map(|u| [key(0, *u, KEYEVENTF_UNICODE), key(0, *u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)]).collect()
}

/// For the tests' file: "scan 10", "scan e0 53", "vk 13", "text é".
fn shown(p: Press) -> String {
    match p {
        Press::Place((s, ext)) => format!("scan {}{s:02x}", if ext { "e0 " } else { "" }),
        Press::Vk(vk, _) => format!("vk {vk:02x}"),
        Press::Text(c) => format!("text {c}"),
        Press::Nothing => String::new(),
    }
}

impl Default for Injector {
    fn default() -> Self {
        Self::new()
    }
}

impl Injector {
    pub fn new() -> Injector {
        Injector {
            keys: BTreeMap::new(),
            after_dead: false,
            buttons: BTreeMap::new(),
            #[cfg(feature = "test-hook")]
            fake: std::env::var_os("PLUME_VIEWER_FAKE_INPUT").map(Into::into),
        }
    }

    fn play(&self, what: &str, inputs: &[INPUT]) {
        #[cfg(feature = "test-hook")]
        if let Some(path) = &self.fake {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                let _ = writeln!(f, "{what}");
            }
            return;
        }
        let _ = what;
        unsafe {
            SendInput(inputs, size_of::<INPUT>() as i32);
        }
    }

    /// A pixel of the image sent → absolute mouse position over all screens (0..65535).
    fn abs(g: &Geom, x: i64, y: i64) -> (i32, i32, i32, i32) {
        let s = g.scale.max(1) as i64;
        let px = g.left as i64 + x.clamp(0, (g.w as i64 - 1).max(0)) * s;
        let py = g.top as i64 + y.clamp(0, (g.h as i64 - 1).max(0)) * s;
        unsafe {
            let (vx, vy) = (GetSystemMetrics(SM_XVIRTUALSCREEN) as i64, GetSystemMetrics(SM_YVIRTUALSCREEN) as i64);
            let (vw, vh) = (GetSystemMetrics(SM_CXVIRTUALSCREEN).max(2) as i64, GetSystemMetrics(SM_CYVIRTUALSCREEN).max(2) as i64);
            (((px - vx) * 65535 / (vw - 1)) as i32, ((py - vy) * 65535 / (vh - 1)) as i32, px as i32, py as i32)
        }
    }

    fn move_to(&self, g: &Geom, m: &Value) -> Option<INPUT> {
        let (x, y) = (m["x"].as_i64()?, m["y"].as_i64()?);
        let (ax, ay, _, _) = Self::abs(g, x, y);
        Some(mouse(ax, ay, 0, MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK))
    }

    /// The keys as Windows takes them (empty: nothing to press).
    fn inputs(p: Press, down: bool) -> Vec<INPUT> {
        let up = if down { KEYBD_EVENT_FLAGS(0) } else { KEYEVENTF_KEYUP };
        let more = |ext: bool| if ext { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) };
        match p {
            Press::Place((scan, ext)) => vec![key(0, scan, KEYEVENTF_SCANCODE | more(ext) | up)],
            Press::Vk(vk, ext) => {
                let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16;
                vec![key(vk, scan, more(ext) | up)]
            }
            // (typed at once when pressed: nothing is held)
            Press::Text(c) if down => typed(c),
            Press::Text(_) | Press::Nothing => Vec::new(),
        }
    }

    fn held(&self, codes: &[&str]) -> bool {
        codes.iter().any(|c| self.keys.contains_key(*c))
    }

    fn mods(&self) -> Mods {
        let ctrl = self.held(&["ControlLeft", "ControlRight"]);
        Mods { shift: self.held(&["ShiftLeft", "ShiftRight"]), altgr: self.held(&["AltRight"]) || (ctrl && self.held(&["AltLeft"])) }
    }

    /// Ctrl and Alt let go before a character is typed as text: held, they would make a shortcut of it. (Alt on its own
    /// opens a window's menu when it comes up: a key that means nothing goes between.)
    fn free_modifiers(&mut self) -> Vec<INPUT> {
        let mut list = Vec::new();
        for code in ["AltLeft", "AltRight", "ControlLeft", "ControlRight"] {
            if let Some(p) = self.keys.remove(code) {
                if code.starts_with("Alt") {
                    list.push(key(0xe8, 0, KEYBD_EVENT_FLAGS(0)));
                    list.push(key(0xe8, 0, KEYEVENTF_KEYUP));
                }
                list.extend(Self::inputs(p, false));
            }
        }
        list
    }

    /// `m`: `c` the key's place, `k` what it typed there, `x` whether it was meant to type (see [`plan`]).
    fn keystroke(&mut self, m: &Value, down: bool, layout: &dyn Layout) {
        let (code, k) = (m["c"].as_str().unwrap_or(""), m["k"].as_str().unwrap_or(""));
        if code.len() > 32 || k.len() > 32 {
            return;
        }
        // a key without a place (a phone's shortcut) goes by what it types
        let name = if code.is_empty() { format!("={}", k.to_lowercase()) } else { code.to_string() };
        if !down {
            // never pressed here: nothing to release
            if let Some(p) = self.keys.remove(&name) {
                let list = Self::inputs(p, false);
                if !list.is_empty() {
                    self.play(&format!("key {name} up {}", shown(p)), &list);
                }
            }
            return;
        }
        let mods = self.mods();
        let p = plan(code, k, m["x"].as_bool(), mods, self.after_dead, layout);
        let modifier = ["Shift", "Control", "Alt", "Meta", "CapsLock"].iter().any(|w| code.starts_with(w));
        if !modifier {
            self.after_dead = k == "Dead" && matches!(p, Press::Place(_));
        }
        if p == Press::Nothing {
            return;
        }
        let mut list = if matches!(p, Press::Text(_)) { self.free_modifiers() } else { Vec::new() };
        // held down, it repeats; pressed another way meanwhile (Shift let go), the first way is released
        if let Some(old) = self.keys.insert(name.clone(), p)
            && old != p
        {
            list.extend(Self::inputs(old, false));
        }
        list.extend(Self::inputs(p, true));
        self.play(&format!("key {name} down {}", shown(p)), &list);
    }

    /// A key pressed and let go.
    fn tap(&mut self, code: &str) {
        let m = serde_json::json!({ "c": code });
        self.keystroke(&m, true, &Windows::now());
        self.keystroke(&m, false, &Windows::now());
    }

    /// Ctrl+V, for a text that is on the clipboard now.
    pub fn paste(&mut self) {
        let list = self.free_modifiers();
        if !list.is_empty() {
            self.play("modifiers up", &list);
        }
        let l = Windows::now();
        for (m, down) in [
            (serde_json::json!({ "c": "ControlLeft" }), true),
            (serde_json::json!({ "c": "", "k": "v", "x": false }), true),
            (serde_json::json!({ "c": "", "k": "v", "x": false }), false),
            (serde_json::json!({ "c": "ControlLeft" }), false),
        ] {
            self.keystroke(&m, down, &l);
        }
    }

    /// The session starts: a screen that Windows turned off comes back on, as when the mouse is touched.
    pub fn wake(&self) {
        self.play("wake", &[mouse(1, 0, 0, MOUSEEVENTF_MOVE), mouse(-1, 0, 0, MOUSEEVENTF_MOVE)]);
    }

    /// One message of the "input" channel.
    pub fn handle(&mut self, g: &Geom, m: &Value) {
        match m["t"].as_str() {
            Some("mm") => {
                if let Some(i) = self.move_to(g, m) {
                    self.play(&format!("move {} {}", m["x"], m["y"]), &[i]);
                }
            }
            Some("mb") => {
                // 3 and 4: the side buttons, "back" and "forward"
                let b = m["b"].as_u64().unwrap_or(0).min(255) as u8;
                let down = m["d"].as_bool().unwrap_or(false);
                let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
                let Some(flags) = self.press(b, down, swapped) else { return };
                let mut list = Vec::new();
                if let Some(i) = self.move_to(g, m) {
                    list.push(i);
                }
                list.push(mouse(0, 0, side(b), flags));
                self.play(&format!("button {b} {} {} {}", if down { "down" } else { "up" }, m["x"], m["y"]), &list);
            }
            Some("wh") => {
                // pixels from the browser → wheel units (120 a notch for ~100 px)
                let dy = (m["dy"].as_f64().unwrap_or(0.0) * 1.2).clamp(-2400.0, 2400.0) as i32;
                let dx = (m["dx"].as_f64().unwrap_or(0.0) * 1.2).clamp(-2400.0, 2400.0) as i32;
                let mut list = Vec::new();
                if dy != 0 {
                    list.push(mouse(0, 0, dy, MOUSEEVENTF_WHEEL));
                }
                if dx != 0 {
                    list.push(mouse(0, 0, -dx, MOUSEEVENTF_HWHEEL));
                }
                if !list.is_empty() {
                    self.play(&format!("wheel {dx} {dy}"), &list);
                }
            }
            Some("kd") => self.keystroke(m, true, &Windows::now()),
            Some("ku") => self.keystroke(m, false, &Windows::now()),
            Some("tx") => {
                let s: String = m["s"].as_str().unwrap_or("").chars().take(500).collect();
                if !s.is_empty() {
                    let mut list = self.free_modifiers();
                    list.extend(s.chars().flat_map(typed));
                    self.after_dead = false;
                    self.play(&format!("text {s}"), &list);
                }
            }
            Some("combo") if m["k"].as_str() == Some("win") => {
                self.tap("MetaLeft");
            }
            _ => {}
        }
    }

    /// A button goes down or up. It comes up as it went down, even if the setting of Windows changed meanwhile; one that
    /// was not pressed here has nothing to release.
    fn press(&mut self, b: u8, down: bool, swapped: bool) -> Option<MOUSE_EVENT_FLAGS> {
        let flags = button(b, down, swapped)?;
        if down {
            let was = *self.buttons.entry(b).or_insert(swapped);
            return if was == swapped { Some(flags) } else { button(b, down, was) };
        }
        button(b, down, self.buttons.remove(&b)?)
    }

    /// Releases what the viewer still holds (it left in the middle of a drag or a shortcut).
    pub fn release_all(&mut self) {
        for (name, p) in std::mem::take(&mut self.keys) {
            let list = Self::inputs(p, false);
            if !list.is_empty() {
                self.play(&format!("release key {name} {}", shown(p)), &list);
            }
        }
        for (b, swapped) in std::mem::take(&mut self.buttons) {
            if let Some(flags) = button(b, false, swapped) {
                self.play(&format!("release button {b}"), &[mouse(0, 0, side(b), flags)]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashSet;

    /// A small French (AZERTY) keyboard, and a small American one.
    struct Fr;
    struct Us;
    const FR: [(u16, char, char); 8] =
        [(0x10, 'a', 'A'), (0x11, 'z', 'Z'), (0x1e, 'q', 'Q'), (0x27, 'm', 'M'), (0x03, 'é', '2'), (0x2e, 'c', 'C'), (0x0b, 'à', '0'), (0x32, ',', '?')];
    const US: [(u16, char, char); 6] = [(0x10, 'q', 'Q'), (0x1e, 'a', 'A'), (0x03, '2', '@'), (0x2e, 'c', 'C'), (0x27, ';', ':'), (0x32, 'm', 'M')];
    fn look(t: &[(u16, char, char)], (scan, _): Place, m: Mods) -> Types {
        t.iter().find(|k| k.0 == scan && !m.altgr).map_or(Types::Nothing, |k| Types::Char(if m.shift { k.2 } else { k.1 }))
    }
    fn find(t: &[(u16, char, char)], c: char) -> Option<Place> {
        t.iter().find(|k| k.1 == c).map(|k| (k.0, false))
    }
    impl Layout for Fr {
        fn types(&self, p: Place, m: Mods) -> Types {
            match (p.0, m.altgr) {
                (0x1a, false) => Types::Dead,     // ^
                (0x0b, true) => Types::Char('@'), // AltGr+à
                _ => look(&FR, p, m),
            }
        }
        fn place_typing(&self, c: char) -> Option<Place> {
            find(&FR, c)
        }
    }
    impl Layout for Us {
        fn types(&self, p: Place, m: Mods) -> Types {
            look(&US, p, m)
        }
        fn place_typing(&self, c: char) -> Option<Place> {
            find(&US, c)
        }
    }
    const NO: Mods = Mods { shift: false, altgr: false };
    const SHIFT: Mods = Mods { shift: true, altgr: false };
    const ALTGR: Mods = Mods { shift: false, altgr: true };

    #[test]
    fn places() {
        assert_eq!(place_of("KeyQ"), Some((0x10, false)));
        assert_eq!(place_of("KeyA"), Some((0x1e, false)));
        assert_eq!(place_of("Semicolon"), Some((0x27, false)));
        assert_eq!(place_of("F12"), Some((0x58, false)));
        assert_eq!(place_of("ArrowLeft"), Some((0x4b, true)));
        assert_eq!((place_of("Keyb"), place_of("Fn"), place_of("F25")), (None, None, None));
        // no two keys at the same place
        let all = "Escape Digit1 Digit2 Digit3 Digit4 Digit5 Digit6 Digit7 Digit8 Digit9 Digit0 Minus Equal Backspace Tab KeyQ KeyW KeyE KeyR KeyT KeyY KeyU KeyI KeyO KeyP \
BracketLeft BracketRight Enter ControlLeft KeyA KeyS KeyD KeyF KeyG KeyH KeyJ KeyK KeyL Semicolon Quote Backquote ShiftLeft Backslash KeyZ KeyX KeyC KeyV KeyB KeyN KeyM \
Comma Period Slash ShiftRight NumpadMultiply AltLeft Space CapsLock F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 NumLock ScrollLock NumpadSubtract NumpadAdd IntlBackslash F11 F12 F13 F23 \
F24 NumpadEnter ControlRight NumpadDivide PrintScreen AltRight Home ArrowUp PageUp ArrowLeft ArrowRight End ArrowDown PageDown Insert Delete MetaLeft MetaRight ContextMenu";
        let mut seen = HashSet::new();
        for code in all.split_whitespace() {
            assert!(seen.insert(place_of(code).unwrap_or_else(|| panic!("{code}"))), "{code}");
        }
    }

    /// Both in French: A, Z, M and the figures type what is written on the keys, with the key itself (games, accents).
    #[test]
    fn the_same_layout_on_both_sides_goes_by_place() {
        for (code, k, m) in [("KeyQ", "a", NO), ("KeyW", "z", NO), ("Semicolon", "m", NO), ("Digit2", "é", NO), ("Digit2", "2", SHIFT), ("Digit0", "@", ALTGR)]
        {
            assert_eq!(plan(code, k, Some(true), m, false, &Fr), Press::Place(place_of(code).unwrap()), "{code} {k}");
        }
        assert_eq!(plan("BracketLeft", "Dead", Some(false), NO, false, &Fr), Press::Place((0x1a, false)));
        // the letter after the accent: some browsers give "ê", others "e"; the key goes, and the PC joins them
        assert_eq!(plan("KeyE", "ê", Some(true), NO, true, &Fr), Press::Place((0x12, false)));
    }

    /// A French keyboard on an American PC, and the other way round: what was typed is what arrives.
    #[test]
    fn another_layout_types_the_character() {
        assert_eq!(plan("KeyQ", "a", Some(true), NO, false, &Us), Press::Text('a'));
        assert_eq!(plan("Digit2", "é", Some(true), NO, false, &Us), Press::Text('é'));
        assert_eq!(plan("Digit0", "@", Some(true), ALTGR, false, &Us), Press::Text('@'));
        assert_eq!(plan("KeyA", "a", Some(true), NO, false, &Fr), Press::Text('a'));
        assert_eq!(plan("KeyC", "c", Some(true), NO, false, &Fr), Press::Place((0x2e, false)), "the same on both");
        // a dead key the PC does not have is not pressed (it would type something else)
        assert_eq!(plan("BracketLeft", "Dead", Some(false), NO, false, &Us), Press::Nothing);
    }

    /// Ctrl+A is "select all" whatever the two layouts; a letter the PC cannot type goes by its Windows key.
    #[test]
    fn shortcuts_follow_the_letter() {
        assert_eq!(plan("KeyQ", "a", Some(false), NO, false, &Fr), Press::Place((0x10, false)));
        assert_eq!(plan("KeyQ", "a", Some(false), NO, false, &Us), Press::Place((0x1e, false)));
        assert_eq!(plan("KeyA", "A", Some(false), SHIFT, false, &Fr), Press::Place((0x10, false)));
        assert_eq!(plan("", "c", Some(false), NO, false, &Us), Press::Place((0x2e, false)), "from a phone: no place");
        assert_eq!(plan("KeyV", "v", Some(false), NO, false, &Us), Press::Vk(b'V' as u16, false));
        assert_eq!(plan("Delete", "Delete", Some(false), NO, false, &Us), Press::Place((0x53, true)));
        // a page from before this rule gives no hint: the place
        assert_eq!(plan("KeyQ", "a", None, NO, false, &Us), Press::Place((0x10, false)));
    }

    #[test]
    fn the_number_pad_follows_the_viewers_num_lock() {
        assert_eq!(plan("Numpad7", "7", Some(true), NO, false, &Us), Press::Vk(VK_NUMPAD7.0, false));
        assert_eq!(plan("Numpad7", "Home", Some(false), NO, false, &Us), Press::Vk(VK_HOME.0, false));
        assert_eq!(plan("NumpadDecimal", ",", Some(true), NO, false, &Us), Press::Vk(VK_DECIMAL.0, false));
        assert_eq!(plan("NumpadEnter", "Enter", Some(false), NO, false, &Us), Press::Place((0x1c, true)));
    }

    fn scans(l: &[INPUT]) -> Vec<(u16, u16, u32)> {
        l.iter().map(|i| unsafe { (i.Anonymous.ki.wVk.0, i.Anonymous.ki.wScan, i.Anonymous.ki.dwFlags.0) }).collect()
    }

    /// Each key is released the way it was pressed, and nothing stays down.
    #[test]
    fn keys_are_released_as_they_were_pressed() {
        // SCANCODE = 8, KEYUP = 2, EXTENDED = 1
        assert_eq!(scans(&Injector::inputs(Press::Place((0x10, false)), true)), vec![(0, 0x10, 8)]);
        assert_eq!(scans(&Injector::inputs(Press::Place((0x53, true)), false)), vec![(0, 0x53, 8 | 2 | 1)]);
        assert_eq!(scans(&typed('é')), vec![(0, 0xe9, 4), (0, 0xe9, 4 | 2)]);
        assert_eq!(typed('😀').len(), 4, "two units, each pressed and released");
        // (nothing is really pressed here: only the list of what is held is looked at)
        let mut i = Injector::new();
        i.keys.insert("ControlLeft".into(), Press::Place((0x1d, false)));
        i.keys.insert("AltRight".into(), Press::Place((0x38, true)));
        assert_eq!(i.mods(), ALTGR);
        let l = scans(&i.free_modifiers());
        assert_eq!(l, vec![(0xe8, 0, 0), (0xe8, 0, 2), (0, 0x38, 8 | 2 | 1), (0, 0x1d, 8 | 2)]);
        assert!(i.keys.is_empty());
        assert_eq!(json!({ "x": true })["x"].as_bool(), Some(true));
    }

    /// A left-handed mouse: a tap stays a click, a long press stays the other button.
    #[test]
    fn the_main_button_is_the_one_windows_says() {
        assert_eq!([button(0, true, false), button(0, false, false)], [Some(MOUSEEVENTF_LEFTDOWN), Some(MOUSEEVENTF_LEFTUP)]);
        assert_eq!([button(2, true, false), button(2, false, false)], [Some(MOUSEEVENTF_RIGHTDOWN), Some(MOUSEEVENTF_RIGHTUP)]);
        assert_eq!([button(0, true, true), button(0, false, true)], [Some(MOUSEEVENTF_RIGHTDOWN), Some(MOUSEEVENTF_RIGHTUP)]);
        assert_eq!([button(2, true, true), button(2, false, true)], [Some(MOUSEEVENTF_LEFTDOWN), Some(MOUSEEVENTF_LEFTUP)]);
        for swapped in [false, true] {
            assert_eq!([button(1, true, swapped), button(1, false, swapped)], [Some(MOUSEEVENTF_MIDDLEDOWN), Some(MOUSEEVENTF_MIDDLEUP)]);
            assert_eq!([button(3, true, swapped), button(4, false, swapped)], [Some(MOUSEEVENTF_XDOWN), Some(MOUSEEVENTF_XUP)]);
            assert_eq!(button(5, true, swapped), None);
        }
        // the setting changes in the middle of a drag: the button that went down is the one that comes up
        let mut i = Injector::new();
        assert_eq!(i.press(0, true, false), Some(MOUSEEVENTF_LEFTDOWN));
        assert_eq!(i.press(0, false, true), Some(MOUSEEVENTF_LEFTUP));
        assert_eq!(i.press(0, false, true), None, "never pressed here: nothing to release");
        assert_eq!(i.press(2, true, true), Some(MOUSEEVENTF_LEFTDOWN));
        assert_eq!(i.buttons, BTreeMap::from([(2, true)]), "remembered for the end of the session");
    }

    /// The layout really in use on this PC answers (read only).
    #[test]
    fn this_pcs_layout() {
        let l = Windows::now();
        assert_eq!(l.types((0x39, false), NO), Types::Char(' '));
        let p = l.place_typing(' ').expect("the space bar");
        assert_eq!(p, (0x39, false));
    }
}
