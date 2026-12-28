//! Startup and shortcuts, without drawing: the one table that says, per app, how it starts with Windows and where
//! its keyboard shortcuts that work everywhere are kept; reading them from each app's own settings file; the
//! conflicts between them and with the keys Windows keeps for itself; and switching a start with Windows.
//!
//! How each app does it (read from its code):
//! - Launcher, Clipboard, Passwords, Backup, Calendar, Viewer, Notepad, Snap, Replay: a value named after the app in
//!   HKCU\Software\Microsoft\Windows\CurrentVersion\Run, `"<exe>" --background`. That value IS the app's setting:
//!   each one reads it back from the registry when it shows its switch (none keeps a copy in its settings file), so
//!   writing the same value here is exactly what the app's own switch does.
//! - Plume FEx: a value "Plume FEx Win+E" (`--hotkey`, the watcher that gives Win+E to Plume FEx) written by FEx
//!   while it opens folders. Shown, not switched: only FEx can change it safely (it also changes what opens folders).
//! - Plume Suite itself: the value "Plume Suite" (`--startup`), with its choice kept in its state (`startup::set`).
//! - Web, Mail, Music, Drop, Media, Task, Clean, PDF, Convert, Cut, Create, Boost (and Plume FEx's window): no start
//!   of their own, but the page gives each one a switch that makes it start: the value named after the app,
//!   `"<exe>"`, so that its window opens at sign-in ([`starts_window`], [`set_window`]). It is the very value Plume
//!   Task's "Add a Plume app" wrote until 1.9.0 (that button left Plume Task in 2.0.0, for this page).
//!
//! Who writes what is one table for the suite: `plume_update::startup::STARTERS`.
//!
//! Tests (PLUME_SUITE_TEST_KEY) read and write under `Software\PlumeSuiteTest\Run`, never the real Run key.

use crate::apps::{self, ALL, App, COUNT};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// How an app starts with Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// The value of this name in the Run key, `"<exe>" --background`; switched here like in the app.
    Run(&'static str),
    /// A value of the Run key the app manages alone (shown, not switched here).
    Own(&'static str),
}

/// Where a shortcut's keys come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// Always these keys (the app has no setting for them).
    Fixed(&'static str),
    /// The same, with those the app takes instead when they write a letter on the person's keyboard: the first that
    /// writes none, else the first (Plume Notepad).
    FirstFree(&'static [&'static str]),
    /// A text field of the app's settings.json ("Alt+Space"), and its value when the file does not say.
    Text { key: &'static str, default: &'static str },
    /// An index field of the app's settings.json into a list of choices, used only while the bool field `on` is
    /// true (both have their defaults). One that writes a letter on the person's keyboard gives way to the first of
    /// `instead` (places in `choices`) that writes none.
    Choice { key: &'static str, choices: &'static [&'static str], instead: &'static [usize], default: usize, on: &'static str, on_default: bool },
    /// These keys while this value of the Run key exists (Plume FEx's Win+E watcher).
    WhileRun { keys: &'static str, value: &'static str },
    /// These keys while the bool field `on` of the app's settings.json is true (Plume Snap's Print Screen).
    WhileOn { keys: &'static str, on: &'static str },
}

/// A keyboard shortcut that works everywhere (RegisterHotKey, or a keyboard watcher).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    /// What it does (English: shown through `tr`).
    pub what: &'static str,
    pub source: Source,
    /// The keys are Windows' own, taken over on purpose (Win+E): not a conflict.
    pub replaces_windows: bool,
}

/// One app of the table.
#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub app: App,
    /// Its folder under %LOCALAPPDATA%\Plume ("": Plume itself, Plume Web's).
    pub folder: &'static str,
    pub start: Option<Start>,
    /// What it does when it starts with Windows (English).
    pub start_what: &'static str,
    pub shortcuts: &'static [Shortcut],
    /// The command-line argument that opens the app on its shortcut's setting, if it has one.
    pub settings_arg: Option<&'static str>,
}

const fn e(app: App, folder: &'static str) -> Entry {
    Entry { app, folder, start: None, start_what: "", shortcuts: &[], settings_arg: None }
}

/// One more of Plume Snap's shortcuts: no keys until the person gives it some.
const fn snap(what: &'static str, key: &'static str) -> Shortcut {
    Shortcut { what, source: Source::Text { key, default: "" }, replaces_windows: false }
}

/// Plume Passwords' auto-type shortcuts (`settings::HOTKEYS` of the app, same order: a new one goes at the end), and
/// which one replaces a shortcut that writes a letter (its `INSTEAD`).
const PASSWORDS_KEYS: &[&str] = &["Ctrl+Alt+A", "Ctrl+Shift+L", "Ctrl+Alt+P", "Ctrl+Alt+G"];
const PASSWORDS_INSTEAD: &[usize] = &[3, 2, 0, 1];

/// Plume Notepad's shortcut and those that replace it (`sys::pick_hotkey` of the app, same order).
const NOTEPAD_KEYS: &[&str] = &["Ctrl+Alt+N", "Ctrl+Alt+P", "Ctrl+Alt+J", "Ctrl+Alt+K", "Ctrl+Alt+H", "Ctrl+Alt+T"];

/// The table, in the order of [`ALL`].
pub const TABLE: [Entry; COUNT] = [
    e(App::Web, ""),
    Entry {
        start: Some(Start::Own("Plume FEx Win+E")),
        start_what: "Gives Win+E to Plume FEx while folders open in it. Change it in Plume FEx.",
        shortcuts: &[Shortcut {
            what: "Opens Plume FEx instead of File Explorer",
            source: Source::WhileRun { keys: "Win+E", value: "Plume FEx Win+E" },
            replaces_windows: true,
        }],
        ..e(App::Fex, "FEx")
    },
    e(App::Mail, "Mail"),
    Entry { start: Some(Start::Run("Plume Viewer")), start_what: "Lets your phone reach this PC as soon as Windows starts.", ..e(App::Viewer, "Viewer") },
    Entry {
        shortcuts: &[Shortcut { what: "Shows or hides the lyrics over games", source: Source::Fixed("Ctrl+Shift+L"), replaces_windows: false }],
        ..e(App::Music, "Music")
    },
    e(App::Drop, "Drop"),
    Entry {
        start: Some(Start::Run("Plume Launcher")),
        start_what: "Waits near the clock for its shortcut.",
        shortcuts: &[Shortcut { what: "Opens the search box", source: Source::Text { key: "hotkey", default: "Alt+Space" }, replaces_windows: false }],
        settings_arg: Some("--settings"),
        ..e(App::Launcher, "Launcher")
    },
    Entry {
        start: Some(Start::Run("Plume Passwords")),
        start_what: "Waits near the clock, locked, so auto-type works.",
        shortcuts: &[Shortcut {
            what: "Types the password of the app in front",
            source: Source::Choice { key: "hotkey", choices: PASSWORDS_KEYS, instead: PASSWORDS_INSTEAD, default: 0, on: "autotype", on_default: true },
            replaces_windows: false,
        }],
        ..e(App::Passwords, "Passwords")
    },
    e(App::Media, "Media"),
    e(App::Task, "Task"),
    e(App::Clean, "Clean"),
    Entry { start: Some(Start::Run("Plume Backup")), start_what: "Runs scheduled backups without opening its window.", ..e(App::Backup, "Backup") },
    Entry {
        start: Some(Start::Run("Plume Clipboard")),
        start_what: "Keeps what you copy from the moment Windows starts.",
        shortcuts: &[Shortcut {
            what: "Opens the clipboard history",
            source: Source::Text { key: "hotkey", default: "Ctrl+Shift+V" },
            replaces_windows: false,
        }],
        ..e(App::Clipboard, "Clipboard")
    },
    e(App::Pdf, "PDF"),
    Entry { start: Some(Start::Run("Plume Calendar")), start_what: "Shows reminders even when its window is closed.", ..e(App::Calendar, "Calendar") },
    e(App::Convert, "Convert"),
    Entry {
        start: Some(Start::Run("Plume Notepad")),
        start_what: "Opens your sticky pads when you sign in.",
        shortcuts: &[Shortcut { what: "Makes a new sticky pad", source: Source::FirstFree(NOTEPAD_KEYS), replaces_windows: false }],
        ..e(App::Notepad, "Notepad")
    },
    e(App::Cut, "Cut"),
    e(App::Create, "Create"),
    e(App::Boost, "Boost"),
    Entry {
        start: Some(Start::Run("Plume Snap")),
        start_what: "Waits near the clock for its shortcut.",
        shortcuts: &[
            Shortcut { what: "Captures an area of the screen", source: Source::Text { key: "key_area", default: "Win+Alt+S" }, replaces_windows: false },
            Shortcut { what: "Capture with Print Screen", source: Source::WhileOn { keys: "PrintScreen", on: "print_screen" }, replaces_windows: false },
            snap("Capture a window", "key_window"),
            snap("Capture the whole screen", "key_screen"),
            snap("Same area again", "key_again"),
            snap("Read text", "key_text"),
            snap("Pick a colour", "key_color"),
            snap("Record the screen", "key_record"),
        ],
        settings_arg: Some("--settings"),
        ..e(App::Snap, "Snap")
    },
    Entry {
        start: Some(Start::Run("Plume Replay")),
        start_what: "Waits for a game, to keep its last moments in memory.",
        shortcuts: &[Shortcut {
            what: "Saves the last moments of the game",
            source: Source::Text { key: "key_save", default: "Alt+F8" },
            replaces_windows: false,
        }],
        settings_arg: Some("--settings"),
        ..e(App::Replay, "Replay")
    },
];

pub fn entry(app: App) -> &'static Entry {
    let e = &TABLE[app as usize];
    debug_assert_eq!(e.app, app);
    e
}

/// The app's data folder (%LOCALAPPDATA%\Plume\<folder>).
pub fn data_folder(app: App) -> PathBuf {
    let f = entry(app).folder;
    if f.is_empty() { apps::plume_data() } else { apps::plume_data().join(f) }
}

/// The app can be switched on and off here (the card's menu and the page).
pub fn switchable(app: App) -> bool {
    matches!(entry(app).start, Some(Start::Run(_)))
}

// ───────────────────────── keys ─────────────────────────

/// Keys as a person presses them: modifiers and one key, compared without caring about order or case.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Keys {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    /// The key's name as shown ("V", "Space", "F9", "Esc").
    pub key: String,
}

/// Names written in more than one way, and how they are shown.
const KEY_NAMES: &[(&str, &str)] = &[
    ("SPACE", "Space"),
    ("TAB", "Tab"),
    ("ENTER", "Enter"),
    ("RETURN", "Enter"),
    ("ESC", "Esc"),
    ("ESCAPE", "Esc"),
    ("DELETE", "Delete"),
    ("DEL", "Delete"),
    ("INSERT", "Insert"),
    ("INS", "Insert"),
    ("HOME", "Home"),
    ("END", "End"),
    ("PAGEUP", "PageUp"),
    ("PGUP", "PageUp"),
    ("PAGEDOWN", "PageDown"),
    ("PGDN", "PageDown"),
    ("PRINTSCREEN", "PrintScreen"),
    ("PRTSC", "PrintScreen"),
    ("PAUSE", "Pause"),
    ("SCROLLLOCK", "ScrollLock"),
    ("NUMMULTIPLY", "NumMultiply"),
    ("NUMPLUS", "NumPlus"),
    ("NUMMINUS", "NumMinus"),
    ("NUMDECIMAL", "NumDecimal"),
    ("NUMDIVIDE", "NumDivide"),
    ("MOUSEMIDDLE", "MouseMiddle"),
    ("MOUSE4", "Mouse4"),
    ("MOUSE5", "Mouse5"),
    ("LEFT", "Left"),
    ("RIGHT", "Right"),
    ("UP", "Up"),
    ("DOWN", "Down"),
];

impl Keys {
    /// "Ctrl+Shift+V", "shift + ctrl + v", "Win+Alt+F9" (the apps' own way of writing them). None: not a
    /// shortcut that works everywhere (an unknown word, nothing, or no Ctrl, Alt or Win: only the keys that write
    /// nothing do without, in Plume Snap and Plume Replay; F12 is kept by Windows for the debuggers).
    pub fn parse(s: &str) -> Option<Keys> {
        // "Ctrl++" would be the + key: not a key any Plume app offers
        let parts: Vec<&str> = s.split('+').map(str::trim).filter(|p| !p.is_empty()).collect();
        let (key, mods) = parts.split_last()?;
        let mut k = Keys::default();
        for m in mods {
            match m.to_lowercase().as_str() {
                "ctrl" | "control" => k.ctrl = true,
                "alt" => k.alt = true,
                "shift" | "maj" => k.shift = true,
                "win" | "windows" => k.win = true,
                _ => return None,
            }
        }
        let up = key.to_uppercase();
        k.key = if let Some((_, shown)) = KEY_NAMES.iter().find(|(n, _)| *n == up) {
            shown.to_string()
        } else if up.chars().count() == 1 {
            up
        } else if let Some(n) = up.strip_prefix("NUM").filter(|n| matches!(n.as_bytes(), [b'0'..=b'9'])) {
            format!("Num{n}")
        } else if let Some(n) = up.strip_prefix("KEY").filter(|n| matches!(n.as_bytes(), [a, b] if a.is_ascii_hexdigit() && b.is_ascii_hexdigit())) {
            // a sign, by the number of its key for Windows
            format!("Key{n}")
        } else {
            let n = up.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()).filter(|n| (1..=24).contains(n))?;
            format!("F{n}")
        };
        const ALONE: [&str; 11] = ["PrintScreen", "Pause", "ScrollLock", "Insert", "Home", "End", "PageUp", "PageDown", "MouseMiddle", "Mouse4", "Mouse5"];
        let f = k.key.strip_prefix('F').and_then(|n| n.parse::<u8>().ok());
        let alone = ALONE.contains(&k.key.as_str()) || k.key.starts_with("Num") || f.is_some_and(|n| n != 12);
        (k.ctrl || k.alt || k.win || alone).then_some(k)
    }

    /// The keys as shown: "Ctrl+Alt+Shift+Win+V".
    pub fn label(&self) -> String {
        let mut s = String::new();
        for (on, n) in [(self.ctrl, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+"), (self.win, "Win+")] {
            if on {
                s.push_str(n);
            }
        }
        s.push_str(printed(&self.key).as_deref().unwrap_or(&self.key));
        s
    }
}

/// What this keyboard has on a sign's key ("KeyDE": "'"), as Plume Snap and Plume Replay show it.
fn printed(key: &str) -> Option<String> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyNameTextW, MAPVK_VK_TO_VSC, MapVirtualKeyW};
    let vk = u32::from_str_radix(key.strip_prefix("Key")?, 16).ok()?;
    let mut buf = [0u16; 32];
    let n = unsafe { GetKeyNameTextW((MapVirtualKeyW(vk, MAPVK_VK_TO_VSC) << 16) as i32, &mut buf) };
    (n > 0).then(|| String::from_utf16_lossy(&buf[..n as usize]))
}

/// Keys Windows keeps for itself (an app that asks for them does not get them, or takes them from Windows).
pub const RESERVED: &[&str] = &[
    "Win+V",
    "Win+Shift+S",
    "Win+L",
    "Win+D",
    "Win+E",
    "Win+R",
    "Win+I",
    "Win+X",
    "Win+A",
    "Win+S",
    "Win+N",
    "Win+H",
    "Win+M",
    "Win+P",
    "Win+K",
    "Win+G",
    "Win+Tab",
    "Win+.",
    "Win+PrintScreen",
    "Alt+Tab",
    "Alt+F4",
    "Alt+Esc",
    "Ctrl+Esc",
    "Ctrl+Shift+Esc",
    "Ctrl+Alt+Delete",
];

pub fn reserved(k: &Keys) -> bool {
    RESERVED.iter().filter_map(|r| Keys::parse(r)).any(|r| r == *k)
}

/// What is wrong with a shortcut's keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Conflict {
    None,
    /// Other Plume apps use the same keys.
    Plume(Vec<App>),
    /// Windows keeps these keys for itself.
    Windows,
    /// Windows' own keys, taken over on purpose (Plume FEx's Win+E).
    Replaces,
}

/// One shortcut of an installed app, as its settings say now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub app: App,
    pub what: &'static str,
    /// The keys (None: the setting says nothing a shortcut can be made of; `raw` is what it says).
    pub keys: Option<Keys>,
    pub raw: String,
    /// In use: the setting is on (Plume Passwords' auto-type, Plume FEx's watcher).
    pub on: bool,
    /// The app has a setting for these keys.
    pub changeable: bool,
    pub conflict: Conflict,
}

/// What the PC says besides the settings files.
#[derive(Clone, Copy)]
pub struct Pc<'a> {
    /// A value of the Run key exists.
    pub run_has: &'a dyn Fn(&str) -> bool,
    /// Ctrl+Alt with this key, and Shift or not, writes a character on one of the person's keyboards (AltGr: "ą" on a
    /// Polish one): an app never takes such a shortcut, Windows would give it the key and the character would be lost.
    pub writes: &'a dyn Fn(u16, bool) -> bool,
}

/// This PC's Run key and keyboards.
pub const THIS_PC: Pc<'static> = Pc { run_has: &run_has, writes: &|vk, shift| plume_ui::window::altgr_character(vk, shift).is_some() };

/// Whether these keys (Ctrl+Alt and a letter) write one, with one of the `shifts`.
fn write_letter(keys: &str, shifts: &[bool], pc: Pc) -> bool {
    let Some(k) = Keys::parse(keys).filter(|k| k.ctrl && k.alt && !k.win) else { return false };
    // (the number of a letter's key is its capital)
    matches!(k.key.as_bytes(), [c @ b'A'..=b'Z'] if shifts.iter().any(|&s| (pc.writes)(*c as u16, s)))
}

/// Reads a shortcut from the app's settings (`settings`: its settings.json, None when absent or unreadable: the
/// app then uses its defaults, like here), the Run key and the keyboards.
pub fn read(app: App, sc: &Shortcut, settings: Option<&Value>, pc: Pc) -> Line {
    let field = |k: &str| settings.and_then(|v| v.get(k));
    let (raw, on, changeable) = match sc.source {
        Source::Fixed(k) => (k.to_string(), true, false),
        Source::FirstFree(list) => {
            // (a new pad's shortcut leaves the capital alone too)
            let k = list.iter().find(|k| !write_letter(k, &[false, true], pc)).unwrap_or(&list[0]);
            (k.to_string(), true, false)
        }
        Source::Text { key, default } => (field(key).and_then(Value::as_str).unwrap_or(default).to_string(), true, true),
        Source::Choice { key, choices, instead, default, on, on_default } => {
            let want = field(key).and_then(Value::as_u64).map_or(default, |i| i as usize).min(choices.len() - 1);
            let taken = |i: usize| write_letter(choices[i], &[false], pc);
            let i = if taken(want) { instead.iter().copied().find(|&i| !taken(i)).unwrap_or(want) } else { want };
            (choices[i].to_string(), field(on).and_then(Value::as_bool).unwrap_or(on_default), true)
        }
        Source::WhileRun { keys, value } => (keys.to_string(), (pc.run_has)(value), false),
        Source::WhileOn { keys, on } => (keys.to_string(), field(on).and_then(Value::as_bool).unwrap_or(false), true),
    };
    let keys = Keys::parse(&raw);
    Line { app, what: sc.what, on: on && keys.is_some(), keys, raw, changeable, conflict: Conflict::None }
}

/// A shortcut that has no keys unless the person wants some is listed only then.
fn shown(sc: &Shortcut, l: &Line) -> bool {
    match sc.source {
        Source::Text { default: "", .. } => !l.raw.trim().is_empty(),
        Source::WhileOn { .. } => l.on,
        _ => true,
    }
}

/// Marks the lines whose keys another line in use also has, or that Windows keeps.
pub fn find_conflicts(lines: &mut [Line]) {
    let used: Vec<(usize, Keys, App)> = lines.iter().enumerate().filter(|(_, l)| l.on).filter_map(|(i, l)| l.keys.clone().map(|k| (i, k, l.app))).collect();
    for (i, k, _) in &used {
        let others: Vec<App> = used.iter().filter(|(j, kk, _)| j != i && kk == k).map(|(_, _, a)| *a).collect();
        let l = &mut lines[*i];
        let replaces = TABLE[l.app as usize].shortcuts.iter().any(|s| s.what == l.what && s.replaces_windows);
        l.conflict = if !others.is_empty() {
            Conflict::Plume(others)
        } else if reserved(k) && replaces {
            Conflict::Replaces
        } else if reserved(k) {
            Conflict::Windows
        } else {
            Conflict::None
        };
    }
}

/// An app's settings.json, as the app reads it (a leading BOM is allowed).
pub fn settings_in(dir: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(dir.join("settings.json")).ok()?;
    serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')).ok().filter(Value::is_object)
}

fn lines_of(app: App, settings: Option<&Value>, pc: Pc) -> Vec<Line> {
    entry(app).shortcuts.iter().map(|sc| (sc, read(app, sc, settings, pc))).filter(|(sc, l)| shown(sc, l)).map(|(_, l)| l).collect()
}

/// Every shortcut of the installed apps (`installed` in the order of [`ALL`]), conflicts marked.
pub fn shortcuts(installed: &[bool; COUNT], pc: Pc) -> Vec<Line> {
    let mut lines = Vec::new();
    for app in apps::SHOWN.iter().map(|&i| ALL[i]).filter(|a| installed[*a as usize]) {
        let e = entry(app);
        if e.shortcuts.is_empty() {
            continue;
        }
        let settings = settings_in(&data_folder(app));
        lines.extend(lines_of(app, settings.as_ref(), pc));
    }
    find_conflicts(&mut lines);
    lines
}

// ───────────────────────── start with Windows ─────────────────────────

/// The Run key (tests: their own key).
pub fn run_key() -> &'static str {
    crate::startup::run_key()
}

/// A value of the Run key exists.
pub fn run_has(value: &str) -> bool {
    apps::reg_text(run_key(), value).is_some()
}

/// The installer's test sandbox: no registry at all.
fn sandbox() -> bool {
    std::env::var_os("PLUME_SETUP_SANDBOX").is_some()
}

/// Who starts how: the suite's one table (`plume_update::startup`).
pub fn starter(app: App) -> &'static plume_update::startup::Starter {
    // (a test compares the two tables: every app is in it)
    plume_update::startup::by_name(app.name()).unwrap_or(&plume_update::startup::STARTERS[0])
}

/// The command the app itself writes for its start with Windows (Plume Task wrote the same in 1.9.0).
pub fn run_command(app: App) -> String {
    starter(app).command(&apps::install_dir())
}

/// The app's start with Windows opens its window (a value named after it, with no argument): the apps with no
/// start of their own, and Plume FEx's window (not its Win+E watcher).
pub fn opens_window(app: App) -> bool {
    starter(app).arg.is_none()
}

/// The app's window opens at sign-in now (switched on here, or added from Plume Task in 1.9.0; Windows' off mark
/// counts).
pub fn starts_window(app: App) -> bool {
    opens_window(app) && crate::startup::start_on(app.name())
}

/// Writes or removes that start, exactly as Plume Task did in 1.9.0. False: not possible.
pub fn set_window(app: App, on: bool) -> bool {
    if !opens_window(app) || sandbox() {
        return false;
    }
    write_run(app.name(), on.then(|| run_command(app)).as_deref())
}

/// Writes a value of the Run key (None: removes it), Windows' off mark of it gone. True when the keys now say so.
fn write_run(value: &str, command: Option<&str>) -> bool {
    crate::startup::set_start_value(value, command)
}

/// The app starts with Windows now (a start turned off in Windows' settings or Task Manager does not).
pub fn starts(app: App) -> bool {
    match entry(app).start {
        Some(Start::Run(v) | Start::Own(v)) => crate::startup::start_on(v),
        None => false,
    }
}

/// Switches the app's start with Windows the way its own switch does. False: not possible (not an app switched
/// here, or the registry refused).
pub fn set_start(app: App, on: bool) -> bool {
    let Some(Start::Run(value)) = entry(app).start else { return false };
    if sandbox() {
        return false;
    }
    write_run(value, on.then(|| run_command(app)).as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sc(app: App) -> &'static Shortcut {
        &entry(app).shortcuts[0]
    }

    /// Without the keyboards of the PC that runs the tests: Ctrl+Alt writes nothing.
    fn read(app: App, sc: &Shortcut, settings: Option<&Value>, run_has: &dyn Fn(&str) -> bool) -> Line {
        super::read(app, sc, settings, Pc { run_has, writes: &|_, _| false })
    }

    fn lines_of(app: App, settings: Option<&Value>, run_has: &dyn Fn(&str) -> bool) -> Vec<Line> {
        super::lines_of(app, settings, Pc { run_has, writes: &|_, _| false })
    }

    /// A settings file written to a folder, read back the way the page reads it.
    fn file(name: &str, text: &str) -> Option<Value> {
        let dir = std::env::temp_dir().join(format!("plume-suite-autostart-{name}-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        std::fs::write(dir.join("settings.json"), text).unwrap();
        let v = settings_in(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        v
    }

    #[test]
    fn table() {
        for (i, e) in TABLE.iter().enumerate() {
            assert_eq!(e.app as usize, i, "the table follows ALL");
            for s in e.shortcuts {
                assert!(!s.what.is_empty());
                if let Source::Fixed(k) | Source::WhileRun { keys: k, .. } | Source::WhileOn { keys: k, .. } = s.source {
                    assert!(Keys::parse(k).is_some(), "{k}");
                }
            }
            if e.start.is_some() {
                assert!(!e.start_what.is_empty(), "{}", e.app.name());
            }
            // the start-up value is named after the app (what the apps write)
            if let Some(Start::Run(v)) = e.start {
                assert_eq!(v, e.app.name());
            }
        }
        for k in PASSWORDS_KEYS.iter().chain(NOTEPAD_KEYS).chain(RESERVED) {
            assert!(Keys::parse(k).is_some(), "{k}");
        }
        assert!(PASSWORDS_INSTEAD.iter().all(|&i| i < PASSWORDS_KEYS.len()));
        let run: Vec<&str> = ALL.iter().filter(|a| switchable(**a)).map(|a| a.key()).collect();
        assert_eq!(run, ["viewer", "launcher", "passwords", "backup", "clipboard", "calendar", "notepad", "snap", "replay"]);
        assert!(!switchable(App::Fex) && entry(App::Fex).start.is_some());
        assert!(data_folder(App::Clipboard).ends_with(r"Plume\Clipboard"));
        assert!(data_folder(App::Pdf).ends_with(r"Plume\PDF"));
        assert!(data_folder(App::Web).ends_with("Plume"));
        assert!(run_command(App::Backup).ends_with(r#"Programs\Plume\plume-backup.exe" --background"#), "{}", run_command(App::Backup));
    }

    /// The hub writes what Plume Task wrote in 1.9.0: one table, the same names and programs as the hub's own.
    #[test]
    fn one_table_with_plume_task() {
        use plume_update::startup::{STARTERS, by_key};
        assert_eq!(STARTERS.len(), COUNT + 1);
        assert_eq!(STARTERS[0].name, "Plume Suite");
        for app in ALL {
            let s = starter(app);
            assert_eq!((s.key, s.name, s.exe), (app.key(), app.name(), app.exe_name()), "{}", app.name());
            // the apps with a start of their own keep it, byte for byte; the others open their window
            match entry(app).start {
                Some(Start::Run(_)) => assert_eq!(s.arg, Some("--background"), "{}", app.name()),
                _ => assert!(s.arg.is_none() && opens_window(app), "{}", app.name()),
            }
        }
        assert_eq!(by_key("suite").unwrap().command(&apps::install_dir()), format!("\"{}\" --startup", apps::suite_exe().display()));
        assert_eq!(run_command(App::Music), format!("\"{}\"", App::Music.exe().display()));
        assert!(!opens_window(App::Clipboard) && opens_window(App::Fex) && opens_window(App::Task));
    }

    #[test]
    fn keys() {
        let k = Keys::parse("Ctrl+Shift+V").unwrap();
        assert_eq!(Keys::parse("shift + ctrl + v"), Some(k.clone()));
        assert_eq!(Keys::parse("Control+Maj+V"), Some(k.clone()));
        assert_eq!(k.label(), "Ctrl+Shift+V");
        assert_eq!(Keys::parse("Win+Alt+F9").unwrap().label(), "Alt+Win+F9");
        assert_eq!(Keys::parse("alt+space").unwrap().label(), "Alt+Space");
        assert_eq!(Keys::parse("Ctrl+Escape"), Keys::parse("Ctrl+Esc"));
        assert_eq!(Keys::parse("Ctrl+;").unwrap().key, ";");
        assert!(Keys::parse("Shift+V").is_none(), "needs Ctrl, Alt or Win");
        assert!(Keys::parse("V").is_none());
        assert!(Keys::parse("").is_none());
        assert!(Keys::parse("Ctrl+Nope").is_none());
        assert!(Keys::parse("Hyper+V").is_none());
        assert!(Keys::parse("Ctrl+F25").is_none());
        assert!(reserved(&Keys::parse("win+shift+s").unwrap()));
        assert!(reserved(&Keys::parse("Alt+Tab").unwrap()));
        assert!(!reserved(&Keys::parse("Alt+Space").unwrap()));
        assert!(!reserved(&Keys::parse("Ctrl+Shift+V").unwrap()));
    }

    /// What Plume Snap and Plume Replay can save and the other apps cannot (their `keys.rs`): the number pad, Pause,
    /// the signs of the keyboard, and the keys that need no Ctrl, Alt or Win.
    #[test]
    fn keys_of_snap_and_replay() {
        for k in [
            "PrintScreen",
            "Pause",
            "F9",
            "F13",
            "F24",
            "Shift+F13",
            "Ctrl+Pause",
            "Alt+Num0",
            "Ctrl+Shift+Num9",
            "Num5",
            "NumPlus",
            "Mouse4",
            "ScrollLock",
            "Insert",
        ] {
            assert_eq!(Keys::parse(k).map(|k| k.label()).as_deref(), Some(k));
        }
        for k in ["F12", "KeyDE", "Space", "Shift+A", "Tab"] {
            assert!(Keys::parse(k).is_none(), "{k} needs Ctrl, Alt or Win");
        }
        // a sign is saved by the number of its key, and shown as it is printed on this keyboard
        assert_eq!(Keys::parse("alt+keyde").unwrap().key, "KeyDE");
        for k in ["Alt+Key", "Alt+KeyD", "Alt+KeyZZ", "Alt+KeyDEF", "Alt+Key+1", "Alt+Num", "Alt+Num10", "Alt+Num+"] {
            assert!(Keys::parse(k).is_none(), "{k}");
        }
        for v in ["Pause", "F9", "Mouse5", "Alt+KeyDE"] {
            assert!(read(App::Replay, sc(App::Replay), Some(&json!({"key_save": v})), &|_| false).on, "{v} is in use");
        }
    }

    #[test]
    fn launcher_format() {
        // what Plume Launcher writes (serde_json pretty)
        let v = file(
            "launcher",
            "{\n  \"hotkey\": \"Ctrl+Space\",\n  \"apps\": true,\n  \"files\": false,\n  \"settings\": true,\n  \"calc\": true,\n  \"web\": true,\n  \"engine\": \"google\",\n  \"theme\": \"system\",\n  \"lang\": \"fr\"\n}",
        );
        let l = read(App::Launcher, sc(App::Launcher), v.as_ref(), &|_| false);
        assert_eq!((l.keys.unwrap().label(), l.on, l.changeable), ("Ctrl+Space".into(), true, true));
        // no file, or a file the app cannot read: its default
        let l = read(App::Launcher, sc(App::Launcher), None, &|_| false);
        assert_eq!(l.keys.unwrap().label(), "Alt+Space");
        assert!(file("broken", "{\"hotkey\": ").is_none());
        // a shortcut the app cannot make: none in use
        let l = read(App::Launcher, sc(App::Launcher), Some(&json!({"hotkey": "Shift+K"})), &|_| false);
        assert!(l.keys.is_none() && !l.on && l.raw == "Shift+K");
    }

    #[test]
    fn clipboard_format() {
        let v = file(
            "clipboard",
            "\u{feff}{\"theme\":\"dark\",\"lang\":\"system\",\"hotkey\":\"Win+Alt+V\",\"max_items\":500,\"days\":30,\"ignored\":[\"keepass.exe\"],\"paused\":false}",
        );
        let l = read(App::Clipboard, sc(App::Clipboard), v.as_ref(), &|_| false);
        assert_eq!(l.keys.unwrap().label(), "Alt+Win+V");
        let l = read(App::Clipboard, sc(App::Clipboard), Some(&json!({"theme": "light"})), &|_| false);
        assert_eq!(l.keys.unwrap().label(), "Ctrl+Shift+V");
        // an empty shortcut: none
        let l = read(App::Clipboard, sc(App::Clipboard), Some(&json!({"hotkey": ""})), &|_| false);
        assert!(!l.on);
    }

    #[test]
    fn replay_format() {
        let line = |v: Option<Value>| read(App::Replay, sc(App::Replay), v.as_ref(), &|_| false);
        // no settings yet: the app's default; other keys; none
        let l = line(None);
        assert_eq!((l.keys.unwrap().label(), l.on, l.changeable), ("Alt+F8".into(), true, true));
        assert_eq!(line(file("replay", "{\n  \"key_save\": \"Ctrl+Shift+F9\"\n}")).keys.unwrap().label(), "Ctrl+Shift+F9");
        assert!(!line(Some(json!({"key_save": ""}))).on);
        assert!(data_folder(App::Replay).ends_with(r"Plume\Replay"));
        // its default keys are nobody else's, with every app on its own defaults
        let mut all: Vec<Line> = ALL.iter().flat_map(|a| entry(*a).shortcuts.iter().map(|s| read(*a, s, None, &|_| true))).collect();
        find_conflicts(&mut all);
        assert_eq!(all.iter().find(|l| l.app == App::Replay).unwrap().conflict, Conflict::None);
    }

    #[test]
    fn every_shortcut_of_snap_is_listed_once_it_has_keys() {
        let lines = |v: Value| lines_of(App::Snap, Some(&v), &|_| false);
        // as Plume Snap writes them when nothing was chosen: one line, as before
        let empty = json!({"key_area": "Win+Alt+S", "key_window": "", "key_screen": "", "key_again": "", "key_text": "", "key_color": "", "key_record": "", "print_screen": false});
        assert_eq!(lines(empty).len(), 1);
        assert_eq!(lines_of(App::Snap, None, &|_| false).len(), 1);
        // a cleared main shortcut still shows
        assert_eq!(lines(json!({"key_area": ""})).len(), 1);
        let all = json!({"print_screen": true, "key_window": "Alt+1", "key_screen": "Alt+2", "key_again": "Alt+3", "key_text": "Alt+4", "key_color": "Alt+5", "key_record": "Alt+6"});
        let all = lines(all);
        assert_eq!(all.len(), 8);
        assert!(all.iter().all(|l| l.on && l.changeable));
        // the keys of another app: each line names the other
        let mut two = lines(json!({"key_text": "Ctrl+Shift+V"}));
        two.extend(lines_of(App::Clipboard, None, &|_| false));
        find_conflicts(&mut two);
        assert_eq!(
            two.iter().map(|l| l.conflict.clone()).collect::<Vec<_>>(),
            [Conflict::None, Conflict::Plume(vec![App::Clipboard]), Conflict::Plume(vec![App::Snap])]
        );
    }

    #[test]
    fn passwords_format() {
        let v = file(
            "passwords",
            "{\n  \"theme\": \"system\",\n  \"lang\": \"system\",\n  \"autolock_min\": 10,\n  \"autotype\": true,\n  \"hotkey\": 1,\n  \"autotype_enter\": false,\n  \"keep_running\": true,\n  \"generator\": {\"length\": 20}\n}",
        );
        let l = read(App::Passwords, sc(App::Passwords), v.as_ref(), &|_| false);
        assert_eq!((l.keys.clone().unwrap().label(), l.on), ("Ctrl+Shift+L".into(), true));
        // auto-type off: shown, not in use; an index past the list: the last one (as the app does)
        let l = read(App::Passwords, sc(App::Passwords), Some(&json!({"autotype": false, "hotkey": 9})), &|_| false);
        assert_eq!((l.keys.unwrap().label(), l.on), ("Ctrl+Alt+G".into(), false));
        let l = read(App::Passwords, sc(App::Passwords), None, &|_| false);
        assert_eq!((l.keys.unwrap().label(), l.on), ("Ctrl+Alt+A".into(), true));
    }

    /// The lists here are the ones of the two apps, read in their code.
    #[test]
    fn the_same_keys_as_the_apps() {
        let between = |s: &'static str, a: &str, b: &str| s.split_once(a).unwrap().1.split_once(b).unwrap().0;
        let quoted = |s: &'static str| s.split('"').skip(1).step_by(2).collect::<Vec<_>>();
        let settings = include_str!("../../../passwords/src/settings.rs");
        assert_eq!(quoted(between(settings, "pub const HOTKEYS", "];")), PASSWORDS_KEYS);
        let instead: Vec<usize> = between(settings, "const INSTEAD: [usize; 4] = [", "]").split(", ").map(|n| n.parse().unwrap()).collect();
        assert_eq!(instead, PASSWORDS_INSTEAD);
        assert_eq!(quoted(between(include_str!("../../../notepad/src/sys.rs"), "const KEYS: [(u8, &str); 6] =", ";")), NOTEPAD_KEYS);
    }

    /// Ctrl+Alt is AltGr: where a shortcut writes a letter, the app uses another one, and the page shows that one.
    #[test]
    fn the_keys_an_app_uses_instead_are_shown() {
        let on = |app: App, v: Option<Value>, writes: &dyn Fn(u16, bool) -> bool| {
            let l = super::read(app, sc(app), v.as_ref(), Pc { run_has: &|_| false, writes });
            assert!(l.on);
            l.raw
        };
        let hotkey = |i: u64| Some(json!({"hotkey": i}));
        // Polish: ą and ń
        let polish = |vk: u16, _: bool| b"ACELNOSXZ".contains(&(vk as u8));
        assert_eq!(on(App::Passwords, None, &polish), "Ctrl+Alt+G");
        assert_eq!(on(App::Passwords, hotkey(1), &polish), "Ctrl+Shift+L");
        assert_eq!(on(App::Passwords, hotkey(2), &polish), "Ctrl+Alt+P");
        assert_eq!(on(App::Notepad, None, &polish), "Ctrl+Alt+P");
        // US-International: á, ö, ñ
        let us_intl = |vk: u16, _: bool| b"APN".contains(&(vk as u8));
        assert_eq!(on(App::Passwords, hotkey(2), &us_intl), "Ctrl+Alt+G");
        assert_eq!(on(App::Notepad, None, &us_intl), "Ctrl+Alt+J");
        // a letter on G too, then on all of them; with Shift only
        assert_eq!(on(App::Passwords, None, &|vk, _| vk != b'P' as u16), "Ctrl+Alt+P");
        assert_eq!(on(App::Passwords, None, &|_, _| true), "Ctrl+Shift+L");
        assert_eq!(on(App::Notepad, None, &|_, _| true), "Ctrl+Alt+N");
        assert_eq!(on(App::Passwords, None, &|_, shift| shift), "Ctrl+Alt+A");
        assert_eq!(on(App::Notepad, None, &|vk, shift| shift && vk == b'N' as u16), "Ctrl+Alt+P");
        // the two on the same keys: said on both
        let pc = Pc { run_has: &|_| false, writes: &polish };
        let mut two = [super::read(App::Passwords, sc(App::Passwords), hotkey(2).as_ref(), pc), super::read(App::Notepad, sc(App::Notepad), None, pc)];
        find_conflicts(&mut two);
        assert_eq!([&two[0].conflict, &two[1].conflict], [&Conflict::Plume(vec![App::Notepad]), &Conflict::Plume(vec![App::Passwords])]);
    }

    #[test]
    fn fixed_and_watcher() {
        let l = read(App::Music, sc(App::Music), None, &|_| false);
        assert_eq!((l.keys.unwrap().label(), l.on, l.changeable), ("Ctrl+Shift+L".into(), true, false));
        let l = read(App::Notepad, sc(App::Notepad), None, &|_| false);
        assert_eq!(l.keys.unwrap().label(), "Ctrl+Alt+N");
        let l = read(App::Fex, sc(App::Fex), None, &|v| v == "Plume FEx Win+E");
        assert!(l.on);
        assert!(!read(App::Fex, sc(App::Fex), None, &|_| false).on);
    }

    #[test]
    fn conflicts() {
        let none = &|_: &str| false;
        let mut lines = vec![
            read(App::Music, sc(App::Music), None, none),
            read(App::Passwords, sc(App::Passwords), Some(&json!({"hotkey": 1})), none),
            read(App::Clipboard, sc(App::Clipboard), Some(&json!({"hotkey": "Win+V"})), none),
            read(App::Launcher, sc(App::Launcher), None, none),
            read(App::Fex, sc(App::Fex), None, &|_| true),
            read(App::Notepad, sc(App::Notepad), None, none),
        ];
        find_conflicts(&mut lines);
        assert_eq!(lines[0].conflict, Conflict::Plume(vec![App::Passwords]));
        assert_eq!(lines[1].conflict, Conflict::Plume(vec![App::Music]));
        assert_eq!(lines[2].conflict, Conflict::Windows);
        assert_eq!(lines[3].conflict, Conflict::None);
        assert_eq!(lines[4].conflict, Conflict::Replaces);
        assert_eq!(lines[5].conflict, Conflict::None);
        // a shortcut that is off takes nothing from the others
        lines[1] = read(App::Passwords, sc(App::Passwords), Some(&json!({"hotkey": 1, "autotype": false})), none);
        lines[0].conflict = Conflict::None;
        find_conflicts(&mut lines);
        assert_eq!(lines[0].conflict, Conflict::None);
        assert_eq!(lines[1].conflict, Conflict::None);
        // two Plume apps on the same keys, written differently
        let mut two = vec![
            read(App::Launcher, sc(App::Launcher), Some(&json!({"hotkey": "ctrl + shift + v"})), none),
            read(App::Clipboard, sc(App::Clipboard), None, none),
        ];
        find_conflicts(&mut two);
        assert_eq!(two[0].conflict, Conflict::Plume(vec![App::Clipboard]));
        assert_eq!(two[1].conflict, Conflict::Plume(vec![App::Launcher]));
    }

    #[test]
    fn desktop_link_names() {
        // the shortcut on the desktop has the app's name, like its Start menu one
        let d = Path::new(r"C:\Desk");
        assert_eq!(apps::link_in(d, App::Clipboard), Path::new(r"C:\Desk\Plume Clipboard.lnk"));
        assert_eq!(apps::link_in(d, App::Pdf), Path::new(r"C:\Desk\Plume PDF.lnk"));
        for app in ALL {
            let l = apps::link_in(d, app);
            assert_eq!(l.file_stem().unwrap().to_string_lossy(), app.name());
            assert_eq!(l.extension().unwrap(), "lnk");
        }
    }
}
