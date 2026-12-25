//! Which game is being played: the window in front, and what is known of its program. A thread of its own follows the
//! windows that come to the front and tells what it sees; it costs nothing while nothing changes.
//!
//! A game is never touched: its process is only asked for its file's name and waited for (`PROCESS_QUERY_LIMITED_INFORMATION`,
//! `SYNCHRONIZE`), Windows tells of the windows in front from outside (no code goes in another program), no key and no
//! mouse is listened to.
//!
//! In three parts: what a program is (`judge`, `best_name`), what is told when (`Mind`), both without Windows so that
//! they can be tested; then what is read from Windows (`Watch`, `running`).

use crate::{
    settings::Rule,
    stores::{self, Stores},
};
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, HWND, LPARAM, RECT, WAIT_FAILED, WAIT_OBJECT_0},
        Graphics::{
            Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
            Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
        },
        Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
        System::{
            Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS},
            Threading::{
                CreateEventW, GetCurrentProcessId, INFINITE, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
                QueryFullProcessImageNameW, SetEvent, WaitForSingleObject,
            },
        },
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext},
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, HSTRING, PCWSTR, PWSTR, w},
};

/// A program with a window: a game, or what may be one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Game {
    pub hwnd: isize,
    pub pid: u32,
    /// Its program file, in small letters ("cs2.exe").
    pub exe: String,
    /// Its name as people know it ("Counter-Strike 2"), else the window's title.
    pub name: String,
}

/// What the watch tells. The same thing is not told twice in a row.
#[derive(Clone, Debug, PartialEq)]
pub enum Seen {
    /// A game is in front. Told again when its window becomes another one.
    Game(Game),
    /// A program that fills the screen, that nothing says to be a game nor not to be one.
    Unknown(Game),
    /// The game told last is still open but no longer in front (`true`: it is put away in the taskbar).
    Away(bool),
    /// The game told last is closed.
    Gone,
}

// ---- what a program is ----

/// What is known of a program from outside.
#[derive(Clone, Debug, Default)]
struct Facts {
    /// In small letters, with its ".exe".
    exe: String,
    path: Option<PathBuf>,
    /// The kind of its window, for the programs that run many others (Java).
    class: String,
    title: String,
    /// The game its folder says it belongs to (`stores::beside`).
    beside: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Verdict {
    Never,
    Game,
    /// Nothing is known of it. (Windows' own list says little without a title of the store: the Game Bar was used in it
    /// once, and that can be a film or another computer.)
    Maybe,
}

/// Programs that are games, installed by no store or by one that does not say where. A star: how the name begins.
const GAMES: [(&str, &str); 98] = [
    ("robloxplayerbeta", "Roblox"),
    ("windows10universal", "Roblox"),
    ("minecraft.windows", "Minecraft"),
    ("valorant-win64-shipping", "Valorant"),
    ("league of legends", "League of Legends"),
    ("fortniteclient-win64-shipping*", "Fortnite"),
    ("osu!", "osu!"),
    ("cs2", "Counter-Strike 2"),
    ("csgo", "Counter-Strike: Global Offensive"),
    ("dota2", "Dota 2"),
    ("gta5", "Grand Theft Auto V"),
    ("gta5_enhanced", "Grand Theft Auto V"),
    ("gtaiv", "Grand Theft Auto IV"),
    ("gta_sa", "Grand Theft Auto: San Andreas"),
    ("gta-vc", "Grand Theft Auto: Vice City"),
    ("rdr2", "Red Dead Redemption 2"),
    ("r5apex*", "Apex Legends"),
    ("rocketleague", "Rocket League"),
    ("tslgame", "PUBG: Battlegrounds"),
    ("rustclient", "Rust"),
    ("escapefromtarkov", "Escape from Tarkov"),
    ("rainbowsix*", "Rainbow Six Siege"),
    ("overwatch", "Overwatch"),
    ("wow", "World of Warcraft"),
    ("wowclassic", "World of Warcraft Classic"),
    ("hearthstone", "Hearthstone"),
    ("diablo iv", "Diablo IV"),
    ("diablo iii64", "Diablo III"),
    ("d2r", "Diablo II: Resurrected"),
    ("sc2_x64", "StarCraft II"),
    ("starcraft", "StarCraft"),
    ("warcraft iii", "Warcraft III"),
    ("heroesofthestorm_x64", "Heroes of the Storm"),
    ("cod", "Call of Duty"),
    ("modernwarfare", "Call of Duty: Modern Warfare"),
    ("bf2042", "Battlefield 2042"),
    ("bf6", "Battlefield 6"),
    ("bfv", "Battlefield V"),
    ("fc24", "EA SPORTS FC 24"),
    ("fc25", "EA SPORTS FC 25"),
    ("fc26", "EA SPORTS FC 26"),
    ("ts4_x64", "The Sims 4"),
    ("ts4_dx9_x64", "The Sims 4"),
    ("genshinimpact", "Genshin Impact"),
    ("starrail", "Honkai: Star Rail"),
    ("zenlesszonezero", "Zenless Zone Zero"),
    ("starcitizen", "Star Citizen"),
    ("destiny2", "Destiny 2"),
    ("warframe.x64", "Warframe"),
    ("pathofexile*", "Path of Exile"),
    ("ffxiv_dx11", "Final Fantasy XIV"),
    ("gw2-64", "Guild Wars 2"),
    ("rs2client", "RuneScape"),
    ("osclient", "Old School RuneScape"),
    ("runelite", "Old School RuneScape"),
    ("albion-online", "Albion Online"),
    ("blackdesert64", "Black Desert"),
    ("lostark", "Lost Ark"),
    ("maplestory", "MapleStory"),
    ("worldoftanks", "World of Tanks"),
    ("worldofwarships64", "World of Warships"),
    ("aces", "War Thunder"),
    ("trackmania", "Trackmania"),
    ("arma3_x64", "Arma 3"),
    ("dayz_x64", "DayZ"),
    ("eldenring", "Elden Ring"),
    ("terraria", "Terraria"),
    ("geometrydash", "Geometry Dash"),
    ("among us", "Among Us"),
    ("vrchat", "VRChat"),
    ("marvel-win64-shipping", "Marvel Rivals"),
    ("clone hero", "Clone Hero"),
    // programs that play the games of consoles and of phones
    ("dolphin", "Dolphin"),
    ("pcsx2*", "PCSX2"),
    ("rpcs3", "RPCS3"),
    ("ppsspp*", "PPSSPP"),
    ("duckstation*", "DuckStation"),
    ("epsxe", "ePSXe"),
    ("retroarch", "RetroArch"),
    ("ryujinx*", "Ryujinx"),
    ("yuzu", "yuzu"),
    ("eden", "Eden"),
    ("cemu", "Cemu"),
    ("citra*", "Citra"),
    ("azahar*", "Azahar"),
    ("melonds", "melonDS"),
    ("desmume*", "DeSmuME"),
    ("mgba", "mGBA"),
    ("visualboyadvance*", "VisualBoyAdvance"),
    ("snes9x*", "Snes9x"),
    ("project64", "Project64"),
    ("emuhawk", "BizHawk"),
    ("mame*", "MAME"),
    ("xemu", "xemu"),
    ("xenia*", "Xenia"),
    ("vita3k", "Vita3K"),
    ("shadps4*", "shadPS4"),
    ("hd-player", "BlueStacks"),
];

/// Programs that are never games, though some fill the screen or are installed by a store of games.
#[rustfmt::skip]
const NEVER: &[&str] = &[
    // browsers
    "chrome", "msedge", "msedgewebview2", "firefox", "brave", "opera", "vivaldi", "arc", "zen", "librewolf", "waterfox", "floorp", "chromium", "thorium",
    "duckduckgo", "iexplore", "browser", "whale", "palemoon", "comet",
    // films, music, streaming
    "vlc", "mpc-hc*", "mpc-be*", "mpv*", "potplayer*", "kmplayer*", "wmplayer", "microsoft.media.player", "video.ui", "smplayer", "stremio*", "plex*", "kodi",
    "jellyfin*", "emby*", "spotify", "itunes", "applemusic", "appletv", "tidal", "deezer", "foobar2000", "musicbee", "winamp", "aimp", "amazon music", "qobuz",
    "netflix", "disney*", "primevideo", "prime video", "hulu", "crunchyroll", "molotov", "twitch",
    // office and reading
    "winword", "excel", "powerpnt", "outlook", "olk", "onenote*", "msaccess", "mspub", "visio", "winproj", "soffice*", "wps", "wpp", "et", "acrobat", "acrord32",
    "foxitpdf*", "sumatrapdf*", "notion*", "obsidian", "evernote", "kindle", "calibre*", "ebook-viewer", "notepad*", "thunderbird",
    // talking
    "discord*", "teams", "ms-teams", "slack", "zoom", "skype", "telegram", "whatsapp*", "signal", "element", "messenger", "webex*", "ciscocollabhost", "teamspeak*",
    "ts3client*", "mumble", "guilded",
    // other computers, and computers inside this one
    "mstsc", "msrdc", "msrdcw", "teamviewer*", "anydesk", "rustdesk", "vncviewer", "tvnviewer", "strwinclt", "wfica32", "cdviewer", "vmconnect", "vmware*", "vmplayer",
    "virtualbox*", "windowssandbox*",
    // what starts games
    "steam", "steamwebhelper", "steamservice", "streaming_client", "epicwebhelper", "unrealcefsubprocess", "galaxyclient*", "gog galaxy*", "upc", "uplay*", "ubisoftconnect*", "eadesktop", "origin",
    "originwebhelperservice", "battle.net", "agent", "riot client", "riotclient*", "leagueclient*", "socialclubhelper", "rockstarservice", "playgtav", "playrdr2",
    "minecraft", "multimc", "modrinth*", "curseforge*", "overwolf*", "lunar client", "feather*", "badlion*", "itch", "playnite*", "heroic", "amazon games*", "xboxpcapp*",
    "xboxapp*", "gamebar*", "fivem", "redm", "robloxstudio*", "roblox studio*", "vortex", "modorganizer*", "nexusmods*", "thunderstore*", "r2modman",
    // recorders, overlays, tools beside games
    "obs", "obs32", "obs64", "medal*", "streamlabs*", "xsplit*", "bdcam*", "bandicam*", "fraps", "sharex", "greenshot", "lightshot", "snippingtool", "screenclippinghost",
    "screentogif", "steelseries*", "outplayed*", "segra", "nvidia*", "nvcontainer", "nvsphelper64", "radeonsoftware", "amdrsserv", "cncmd", "intelgraphicssoftware",
    "armourycrate*", "armoury crate*", "lghub*", "razer*", "icue", "logitech*", "wallpaper32", "wallpaper64", "wallpaperservice32", "webwallpaper32", "crosshairx*", "losslessscaling",
    "borderlessgaming", "rtss*", "msiafterburner", "fpsmonitor", "capframex", "soundpad", "voicemod*", "voicemeeter*", "vtube studio", "vrmonitor", "vrserver", "vrcompositor",
    "vrdashboard", "3dmark*", "cheatengine*", "cheat engine*",
    // making things
    "photoshop", "illustrator", "afterfx", "adobe*", "resolve", "lightroom*", "indesign", "blender", "3dsmax", "maya", "cinema 4d", "unity", "unity hub", "unrealeditor*",
    "ue4editor*", "godot*", "gamemaker", "rpgmv", "devenv", "code", "code - insiders", "cursor", "windsurf", "zed", "rider64", "idea64", "pycharm64", "webstorm64",
    "clion64", "studio64", "sublime_text", "windowsterminal", "wezterm-gui", "alacritty", "openconsole", "cmd", "powershell*", "pwsh", "figma*", "canva", "krita", "gimp*",
    "paintdotnet", "inkscape", "audacity", "fl64", "ableton*", "reaper", "capcut", "vegas*", "aseprite", "sketchup", "acad", "claude", "chatgpt", "python*", "node", "electron",
    // looking after the PC
    "explorer", "photos", "microsoft.photos", "mspaint", "paint", "calculatorapp", "systemsettings", "applicationframehost", "textinputhost", "shellexperiencehost",
    "searchhost", "startmenuexperiencehost", "lockapp", "logonui", "taskmgr", "dwm", "widgets", "powertoys*", "i_view32", "i_view64", "xnview*", "fsviewer", "honeyview",
    "imageglass", "everything", "totalcmd*", "7zfm", "winrar", "bitwarden", "1password", "keepass*", "onedrive", "dropbox", "phoneexperiencehost", "rainmeter", "lively*",
];

/// Those of them whose name is a plain word: in the folder of a game, it is the game.
const WORDS: [&str; 15] =
    ["arc", "zen", "comet", "whale", "opera", "brave", "element", "signal", "agent", "origin", "vortex", "maya", "resolve", "cursor", "paint"];

/// Parts of the names of the programs that come with a game and are not it.
const BESIDE: [&str; 24] = [
    "launcher",
    "crashreport",
    "crashhandler",
    "crash_handler",
    "crashpad",
    "crashsender",
    "crashdump",
    "bugreport",
    "bugsplat",
    "unins",
    "setup",
    "install",
    "redist",
    "dotnet",
    "updater",
    "patcher",
    "easyanticheat",
    "anticheat",
    "start_protected_game",
    "battleye",
    "beservice",
    "touchup",
    "webhelper",
    "cefprocess",
];

/// "cs2.exe" → "cs2".
fn stem(exe: &str) -> &str {
    exe.strip_suffix(".exe").unwrap_or(exe)
}

/// `pattern` : a name, or how it begins when a star ends it.
fn is_like(name: &str, pattern: &str) -> bool {
    pattern.strip_suffix('*').map_or(name == pattern, |p| name.starts_with(p))
}

/// FiveM and RedM: the program that plays has the number of the game's version in its name, which changes with the
/// server ("FiveM_b3095_GTAProcess.exe").
fn cfx(stem: &str) -> Option<&'static str> {
    let named = stem.ends_with("_gtaprocess") || stem.ends_with("_rdrprocess");
    match () {
        _ if !named => None,
        _ if stem.starts_with("fivem_") => Some("FiveM"),
        _ if stem.starts_with("redm_") => Some("RedM"),
        _ => None,
    }
}

fn known_game(stem: &str) -> Option<&'static str> {
    cfx(stem).or_else(|| GAMES.iter().find(|g| is_like(stem, g.0)).map(|g| g.1))
}

fn is_java(stem: &str) -> bool {
    matches!(stem, "javaw" | "java")
}

/// The windows Java's games draw in; its other programs (the launchers of Minecraft among them) have others.
fn java_game(class: &str) -> bool {
    class.starts_with("GLFW") || class.starts_with("LWJGL")
}

fn plume(stem: &str) -> bool {
    stem == "plume" || stem == "plumesetup" || stem.starts_with("plume-")
}

/// Windows' own programs, by where they are.
fn of_windows(path: &Path) -> bool {
    let p = stores::plain(path);
    let win = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase();
    p.strip_prefix(win.trim_end_matches('\\')).is_some_and(|r| r.starts_with('\\'))
        || p.contains(r"\windowsapps\microsoft.windows")
        || p.contains(r"\windowsapps\microsoftwindows.")
}

/// What is known without looking at the program in front.
#[derive(Default)]
struct Known {
    rules: Vec<Rule>,
    stores: Stores,
}

impl Known {
    fn rule(&self, exe: &str) -> Option<&Rule> {
        self.rules.iter().find(|r| r.exe == exe)
    }
}

fn judge(f: &Facts, k: &Known) -> Verdict {
    let s = stem(&f.exe);
    if s.is_empty() {
        return Verdict::Never;
    }
    if let Some(r) = k.rule(&f.exe) {
        return if r.take { Verdict::Game } else { Verdict::Never };
    }
    let path = f.path.as_deref();
    let beside_game = BESIDE.iter().any(|p| s.contains(p)) || s.ends_with("helper");
    if plume(s) || beside_game || f.exe.ends_with(".scr") || path.is_some_and(of_windows) {
        return Verdict::Never;
    }
    let installed = f.beside.is_some() || path.is_some_and(|p| k.stores.name_of(p).is_some());
    if NEVER.iter().any(|n| is_like(s, n)) && !(installed && WORDS.contains(&s)) {
        return Verdict::Never;
    }
    if is_java(s) && !installed {
        return if java_game(&f.class) { Verdict::Game } else { Verdict::Maybe };
    }
    let marked = path.and_then(|p| k.stores.marked(p));
    if installed || marked == Some(true) || known_game(s).is_some() {
        return Verdict::Game;
    }
    Verdict::Maybe
}

/// Without the marks, the spaces and the end of names that are too long.
fn clean(name: &str) -> String {
    let mut s: String =
        name.chars().filter(|c| !matches!(c, '™' | '®' | '©' | '\u{200b}' | '\u{feff}')).map(|c| if c.is_control() { ' ' } else { c }).collect();
    for mark in ["(TM)", "(tm)", "(R)", "(C)"] {
        s = s.replace(mark, "");
    }
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = s.chars().take(60).collect();
    cut.trim().to_string()
}

/// Names that programs carry without having chosen them: the tool they were made with, or nothing.
fn says_nothing(name: &str) -> bool {
    const SAME: [&str; 25] = [
        "unity",
        "unity player",
        "unityplayer",
        "ue4",
        "ue5",
        "ue4game",
        "ue5game",
        "unrealgame",
        "bootstrappackagedgame",
        "java",
        "electron",
        "nw.js",
        "nwjs",
        "chromium",
        "cef",
        "game",
        "application",
        "app",
        "launcher",
        "setup",
        "default",
        "client",
        "main",
        "win64",
        "engine",
    ];
    let n = name.to_lowercase();
    let begins =
        ["unreal engine", "java(", "java platform", "openjdk", "zulu", "godot engine", "gamemaker", "todo:", "<", "microsoft windows operating", "adobe air"];
    n.is_empty()
        || SAME.contains(&n.as_str())
        || begins.iter().any(|b| n.starts_with(b))
        || !n.chars().any(char::is_alphanumeric)
        || n.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ','))
}

/// A name the person or a store gave: taken as it is (there are games called "140").
fn given(name: &str) -> Option<String> {
    Some(clean(name)).filter(|n| !n.is_empty())
}

/// The name people know a program by. `written`: the product's name and the description its file carries.
fn best_name(f: &Facts, k: &Known, written: impl FnOnce() -> [Option<String>; 2]) -> String {
    let good = |n: &str| Some(clean(n)).filter(|n| !says_nothing(n));
    if let Some(n) = k.rule(&f.exe).and_then(|r| given(&r.name)) {
        return n;
    }
    let s = stem(&f.exe);
    let file = || {
        // ("Moon-Win64-Shipping": how Unreal Engine names them)
        let own = f.path.as_deref().and_then(|p| p.file_stem()).map_or_else(|| s.to_string(), |n| n.to_string_lossy().into_owned());
        let short = own.split("-Win64").next().unwrap_or(&own).to_string();
        good(&short).unwrap_or(own)
    };
    let path = f.path.as_deref();
    let store = path.and_then(|p| k.stores.name_of(p)).and_then(given).or_else(|| f.beside.as_deref().and_then(given));
    if is_java(s) {
        let (t, p) = (f.title.to_lowercase(), f.path.as_deref().map(stores::plain).unwrap_or_default());
        let minecraft = ["minecraft", "lunar client", "badlion", "labymod", "feather"].iter().any(|n| t.contains(n))
            || ["minecraft", "lunarclient"].iter().any(|n| p.contains(n));
        return if minecraft { "Minecraft".into() } else { store.or_else(|| good(&f.title)).unwrap_or_else(file) };
    }
    store
        .or_else(|| known_game(s).map(String::from))
        .or_else(|| written().iter().flatten().find_map(|n| good(n.trim().trim_end_matches(".exe"))))
        .or_else(|| path.and_then(Path::parent).and_then(stores::folder_name).and_then(|n| good(&n)))
        .or_else(|| good(&f.title))
        .unwrap_or_else(file)
}

// ---- the windows of a program ----

/// A window as it is now.
#[derive(Clone, Debug, Default, PartialEq)]
struct Win {
    hwnd: isize,
    /// The program that owns it for Windows, and the one that draws in it: they differ for the apps of Windows' store.
    owner: u32,
    pid: u32,
    class: String,
    title: String,
    /// Its size (the one it will come back to when it is in the taskbar).
    w: i32,
    h: i32,
    /// It covers a whole screen and has no title bar.
    fills: bool,
    shown: bool,
    /// In the taskbar, or on another desktop.
    hidden: bool,
    /// No taskbar button: a palette, a bubble.
    tool: bool,
    /// Drawn over the others without being one of them (an overlay, a notification).
    over: bool,
}

/// About the smallest window a game is played in: below are splash screens and launchers.
const LEAST: (i32, i32) = (630, 350);

/// A window a game can be played in.
fn solid(w: &Win) -> bool {
    let kind = !matches!(w.class.as_str(), "ConsoleWindowClass" | "#32770" | "Ghost" | "SplashScreen" | "IME") && !w.class.starts_with("CASCADIA");
    w.shown && !w.tool && kind && w.w >= LEAST.0 && w.h >= LEAST.1
}

fn area(w: &Win) -> i64 {
    w.w as i64 * w.h as i64
}

/// The window to keep, among those of a game: the one in front, unless the one that is kept or another is larger (a
/// console, a list of players beside the game).
fn pick<'a>(front: Option<&'a Win>, now: Option<&'a Win>, all: &'a [Win]) -> Option<&'a Win> {
    let front = front.filter(|w| solid(w));
    if let Some(now) = now {
        return Some(front.filter(|f| area(f) >= area(now)).unwrap_or(now));
    }
    let on_screen = all.iter().filter(|w| solid(w) && !w.hidden).max_by_key(|w| area(w));
    match (front, on_screen.or_else(|| all.iter().filter(|w| solid(w)).max_by_key(|w| area(w)))) {
        (Some(f), Some(l)) => Some(if area(f) >= area(l) { f } else { l }),
        (f, l) => f.or(l),
    }
}

// ---- what is told, and when ----

/// What is in front.
#[derive(Clone, Debug, PartialEq)]
enum Front {
    /// Nothing that counts: an overlay, a notification, Windows changing from one window to another, Plume Replay itself.
    Nothing,
    Other,
    Game(Game),
    /// A program nothing is known of, that fills the screen.
    Full(Game),
}

/// What became of the game being followed.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Still {
    Here {
        hwnd: isize,
        hidden: bool,
    },
    /// Its program runs and has no window.
    Lost,
    Ended,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    Front,
    Behind,
    Hidden,
}

struct Follow {
    game: Game,
    /// Where it was told to be.
    place: Place,
    /// Since when it is no longer there, and since when it has no window (milliseconds).
    leaving: Option<u64>,
    lost: Option<u64>,
}

/// What was told, and what is about to be. Times are in milliseconds, of any clock.
#[derive(Default)]
struct Mind {
    game: Option<Follow>,
    unknown: Option<Game>,
    /// Since when the unknown one is no longer in front.
    unknown_leaving: Option<u64>,
    /// A program fills the screen since that moment.
    full: Option<(u32, u64)>,
}

/// Another window comes in front for less than this: it was only passing.
const PASSING: u64 = 800;
/// A game without a window for this long is closed for the person.
const LOST: u64 = 3000;
/// A program must fill the screen for this long before a question is asked about it.
const FULL: u64 = 2000;
/// How often a window that is being made again is looked for.
const SEEK: u64 = 250;

impl Mind {
    /// What must be told. `still`: about the game followed, when there is one.
    fn look(&mut self, now: u64, still: Still, mut front: Front) -> Vec<Seen> {
        let mut out = vec![];
        if let Some(f) = &mut self.game {
            let closed = match still {
                Still::Ended => true,
                Still::Lost => {
                    f.leaving = None;
                    now - *f.lost.get_or_insert(now) >= LOST
                }
                Still::Here { hwnd, hidden } => {
                    f.lost = None;
                    f.moved(now, hwnd, hidden, &front, &mut out);
                    false
                }
            };
            if closed {
                // (what is still seen of it is the last of it)
                if matches!(&front, Front::Game(g) if g.pid == f.game.pid) {
                    front = Front::Nothing;
                }
                self.game = None;
                out.push(Seen::Gone);
            }
            if !out.is_empty() {
                // (that replaces a question asked over it, which is told again if its program is still there)
                self.unknown = None;
            }
        }
        if !matches!(front, Front::Full(_)) {
            self.full = None;
        }
        match front {
            Front::Nothing => self.unknown_leaving = None,
            Front::Game(g) if self.game.as_ref().is_some_and(|f| f.game.pid == g.pid) => {
                // (the answer to a question asked over it: said, even if the game never left)
                if self.unknown.take().is_some()
                    && let Some(f) = &mut self.game
                {
                    (f.place, f.leaving) = (Place::Front, None);
                    out.push(Seen::Game(f.game.clone()));
                }
            }
            Front::Game(g) => {
                self.unknown = None;
                out.push(Seen::Game(g.clone()));
                self.game = Some(Follow { game: g, place: Place::Front, leaving: None, lost: None });
            }
            Front::Full(g) => {
                self.unknown_leaving = None;
                let since = match self.full {
                    Some((pid, t)) if pid == g.pid => t,
                    _ => now,
                };
                self.full = Some((g.pid, since));
                if now - since >= FULL && self.unknown.as_ref().is_none_or(|u| (u.pid, u.hwnd) != (g.pid, g.hwnd)) {
                    out.push(Seen::Unknown(g.clone()));
                    self.unknown = Some(g);
                } else if self.unknown.as_ref().is_some_and(|u| u.pid != g.pid) {
                    self.unknown = None;
                    out.push(self.away());
                }
            }
            Front::Other => {
                if self.unknown.is_some() && now - *self.unknown_leaving.get_or_insert(now) >= PASSING {
                    self.unknown = None;
                    out.push(self.away());
                }
            }
        }
        if self.unknown.is_none() {
            self.unknown_leaving = None;
        }
        out
    }

    fn away(&self) -> Seen {
        Seen::Away(self.game.as_ref().is_some_and(|f| f.place == Place::Hidden))
    }

    /// The person said in the settings that the program asked about is not a game: the question goes.
    fn refuse(&mut self) -> Option<Seen> {
        self.unknown.take().map(|_| self.away())
    }

    /// The person said that the game followed is not one.
    fn forget(&mut self) -> Option<Seen> {
        self.game.take().map(|_| Seen::Gone)
    }

    /// In how long to look again, though nothing happens until then.
    fn next(&self, now: u64) -> Option<u64> {
        let at = [
            self.game.as_ref().and_then(|f| f.leaving).map(|t| t + PASSING),
            self.game.as_ref().and_then(|f| f.lost).map(|_| now + SEEK),
            self.unknown_leaving.map(|t| t + PASSING),
            self.full.filter(|f| self.unknown.as_ref().is_none_or(|u| u.pid != f.0)).map(|f| f.1 + FULL),
        ];
        at.into_iter().flatten().min().map(|t| t.saturating_sub(now))
    }
}

impl Follow {
    fn moved(&mut self, now: u64, hwnd: isize, hidden: bool, front: &Front, out: &mut Vec<Seen>) {
        let game = |f: &mut Follow, out: &mut Vec<Seen>| {
            f.place = Place::Front;
            f.leaving = None;
            out.push(Seen::Game(f.game.clone()));
        };
        let mut renamed = false;
        if let Front::Game(g) = front
            && g.pid == self.game.pid
            && g.name != self.game.name
        {
            self.game.name = g.name.clone();
            renamed = true;
        }
        if hwnd != self.game.hwnd {
            self.game.hwnd = hwnd;
            renamed = true;
        }
        if renamed {
            game(self, out);
        }
        let place = match front {
            _ if hidden => Place::Hidden,
            Front::Game(g) if g.pid == self.game.pid => Place::Front,
            Front::Nothing if self.place != Place::Hidden => self.place,
            Front::Nothing => Place::Front,
            _ => Place::Behind,
        };
        match place {
            p if p == self.place => self.leaving = None,
            Place::Front => game(self, out),
            _ => {
                // (it is on the screen again, though behind another window: that is said first)
                if self.place == Place::Hidden {
                    game(self, out);
                }
                if now - *self.leaving.get_or_insert(now) >= PASSING {
                    self.place = place;
                    self.leaving = None;
                    out.push(Seen::Away(place == Place::Hidden));
                }
            }
        }
    }
}

// ---- what Windows says ----

/// Closed when it goes.
struct Handle(HANDLE);
// SAFETY: a handle of the kernel (an event, a process) is used the same from any thread.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// The least that can be asked of a process: which file it runs, and to be told of its end when Windows allows it.
fn open(pid: u32) -> Option<(Handle, bool)> {
    unsafe {
        let both = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, false, pid).map(|h| (Handle(h), true));
        both.or_else(|_| OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).map(|h| (Handle(h), false))).ok()
    }
}

/// The program a process runs. Without the right to ask it, its name alone, from Windows' list.
fn program(pid: u32) -> Option<(String, Option<PathBuf>)> {
    let path = open(pid).and_then(|(h, _)| {
        // (as long as a path can be)
        let mut buf = vec![0u16; 32_768];
        let mut n = buf.len() as u32;
        unsafe { QueryFullProcessImageNameW(h.0, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).ok()? };
        Some(PathBuf::from(String::from_utf16_lossy(&buf[..n as usize])))
    });
    match path {
        Some(p) => Some((p.file_name()?.to_string_lossy().to_lowercase(), Some(p))),
        None => listed(pid).map(|n| (n.to_lowercase(), None)),
    }
}

fn listed(pid: u32) -> Option<String> {
    unsafe {
        let list = Handle(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?);
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(list.0, &mut e).is_ok();
        while more {
            if e.th32ProcessID == pid {
                return Some(text_of(&e.szExeFile));
            }
            more = Process32NextW(list.0, &mut e).is_ok();
        }
        None
    }
}

fn text_of(b: &[u16]) -> String {
    String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())])
}

fn owner_of(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    pid
}

fn cloaked(hwnd: HWND) -> bool {
    let mut v = 0u32;
    unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut v as *mut u32 as _, 4).is_ok() && v != 0 }
}

/// The frame Windows puts around the apps of its store: another program than theirs.
const FRAME: &str = "ApplicationFrameWindow";

fn read(hwnd: HWND) -> Win {
    unsafe {
        let mut buf = [0u16; 300];
        let n = GetClassNameW(hwnd, &mut buf).max(0) as usize;
        let class = String::from_utf16_lossy(&buf[..n]);
        // (Windows keeps the title of the windows of others: the program is not asked, even if it is stuck)
        let n = GetWindowTextW(hwnd, &mut buf).max(0) as usize;
        let title = String::from_utf16_lossy(&buf[..n]);
        let owner = owner_of(hwnd);
        let pid = match class.as_str() {
            FRAME => FindWindowExW(Some(hwnd), None, w!("Windows.UI.Core.CoreWindow"), None).map_or(0, owner_of),
            _ => owner,
        };
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let on = |f: WINDOW_EX_STYLE| ex & f.0 != 0;
        let iconic = IsIconic(hwnd).as_bool();
        let desktop = matches!(class.as_str(), "Progman" | "WorkerW");
        let mut r = RECT::default();
        if iconic {
            let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            let _ = GetWindowPlacement(hwnd, &mut p);
            r = p.rcNormalPosition;
        } else {
            let _ = GetWindowRect(hwnd, &mut r);
        }
        Win {
            hwnd: hwnd.0 as isize,
            owner,
            pid,
            class,
            title,
            w: r.right - r.left,
            h: r.bottom - r.top,
            fills: fills(hwnd),
            shown: IsWindowVisible(hwnd).as_bool(),
            hidden: iconic || cloaked(hwnd),
            tool: on(WS_EX_TOOLWINDOW) && !on(WS_EX_APPWINDOW),
            // (the desktop is made like one, and is what is left when a game is closed)
            over: !desktop && (on(WS_EX_TOOLWINDOW) || on(WS_EX_NOACTIVATE) || (on(WS_EX_LAYERED) && (on(WS_EX_TRANSPARENT) || on(WS_EX_TOPMOST)))),
        }
    }
}

/// The window is still open. (One that is stuck, while a game loads for example, is hidden by Windows behind a picture
/// of itself.)
fn there(hwnd: HWND) -> bool {
    unsafe { IsWindowVisible(hwnd).as_bool() || IsHungAppWindow(hwnd).as_bool() }
}

/// It covers a whole screen, without a title bar.
fn fills(hwnd: HWND) -> bool {
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        // (a window made as large as it can be: its borders go out of the screen)
        let maximized = style & WS_THICKFRAME.0 != 0 && IsZoomed(hwnd).as_bool();
        if style & WS_CAPTION.0 == WS_CAPTION.0 || maximized || IsIconic(hwnd).as_bool() {
            return false;
        }
        let mut r = RECT::default();
        GetWindowRect(hwnd, &mut r).is_ok() && covers(&r, &screen_of(hwnd))
    }
}

fn screen_of(hwnd: HWND) -> RECT {
    let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut i);
    }
    i.rcMonitor
}

/// The window hides the whole screen, or all but a line or two.
fn covers(w: &RECT, screen: &RECT) -> bool {
    screen.right > screen.left && w.left <= screen.left + 2 && w.top <= screen.top + 2 && w.right >= screen.right - 2 && w.bottom >= screen.bottom - 2
}

/// Every window of the screen, the front ones first, given to `f`.
fn each_window(mut f: impl FnMut(HWND)) {
    unsafe extern "system" fn one<F: FnMut(HWND)>(hwnd: HWND, f: LPARAM) -> BOOL {
        // SAFETY: the closure of `each_window`, which waits for EnumWindows to be over
        unsafe { (*(f.0 as *mut F))(hwnd) };
        true.into()
    }
    fn go<F: FnMut(HWND)>(f: &mut F) {
        unsafe {
            let _ = EnumWindows(Some(one::<F>), LPARAM(f as *mut F as isize));
        }
    }
    go(&mut f);
}

/// A desktop nobody looks at has no window in front, and no event says that one comes: the tests that open windows there
/// (PLUME_REPLAY_FRONT=top) take the one above the others, looked at often.
#[cfg(any(test, feature = "test-hook"))]
fn front_for_test() -> Option<HWND> {
    std::env::var_os("PLUME_REPLAY_FRONT")?;
    let mut top = HWND::default();
    each_window(|h| {
        // (Windows puts a mark of its own above all on such a desktop)
        if top.is_invalid()
            && unsafe { IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() }
            && !read(h).class.starts_with("UAC")
            && !read(h).title.starts_with("UAC")
        {
            top = h;
        }
    });
    Some(top)
}

fn in_front() -> HWND {
    #[cfg(any(test, feature = "test-hook"))]
    if let Some(h) = front_for_test() {
        return h;
    }
    unsafe { GetForegroundWindow() }
}

fn windows_of(pid: u32) -> Vec<Win> {
    let mut out = vec![];
    each_window(|h| {
        if unsafe { !IsWindowVisible(h).as_bool() } {
            return;
        }
        let owner = owner_of(h);
        let frame = || {
            let mut b = [0u16; 32];
            let n = unsafe { GetClassNameW(h, &mut b) }.max(0) as usize;
            String::from_utf16_lossy(&b[..n]) == FRAME
        };
        if owner == pid || (owner != 0 && frame()) {
            let w = read(h);
            if w.pid == pid {
                out.push(w);
            }
        }
    });
    out
}

/// The name of the product and the description a program's file carries.
fn written(path: &Path) -> [Option<String>; 2] {
    let file = HSTRING::from(path.as_os_str());
    unsafe {
        let size = GetFileVersionInfoSizeW(&file, None);
        if size == 0 || size > 4 << 20 {
            return [None, None];
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(&file, None, size, data.as_mut_ptr() as _).is_err() {
            return [None, None];
        }
        let query = |what: PCWSTR| {
            let (mut p, mut n) = (std::ptr::null_mut(), 0u32);
            VerQueryValueW(data.as_ptr() as _, what, &mut p, &mut n).as_bool().then_some((p as *const u16, n as usize)).filter(|(p, n)| !p.is_null() && *n > 0)
        };
        let Some((p, _)) = query(w!("\\VarFileInfo\\Translation")).filter(|t| t.1 >= 4) else { return [None, None] };
        let (lang, page) = (p.read_unaligned(), p.add(1).read_unaligned());
        ["ProductName", "FileDescription"].map(|k| {
            let (p, n) = query(PCWSTR(HSTRING::from(format!("\\StringFileInfo\\{lang:04x}{page:04x}\\{k}")).as_ptr()))?;
            let s: Vec<u16> = (0..n).map(|i| p.add(i).read_unaligned()).take_while(|c| *c != 0).collect();
            Some(String::from_utf16_lossy(&s))
        })
    }
}

// ---- the watch ----

/// What the app says to the thread.
struct Orders {
    rules: Mutex<Option<Vec<Rule>>>,
    stop: AtomicBool,
    /// Rung when one of them changes.
    bell: Handle,
}

/// Follows the games until it is dropped.
pub struct Watch {
    orders: Option<Arc<Orders>>,
}

impl Watch {
    /// `rules`: what the person said of some programs, which counts more than all the rest. `tell` is called from the
    /// watch's own thread.
    pub fn start(rules: Vec<Rule>, tell: impl Fn(Seen) + Send + 'static) -> Watch {
        let orders = unsafe { CreateEventW(None, false, false, None) }
            .ok()
            .map(|e| Arc::new(Orders { rules: Mutex::default(), stop: AtomicBool::new(false), bell: Handle(e) }));
        if let Some(o) = orders.clone() {
            let _ = std::thread::Builder::new().name("games".into()).spawn(move || Watcher::new(o, rules, tell).run());
        }
        Watch { orders }
    }

    /// The person said something else: what is in front is looked at again.
    pub fn rules(&self, rules: Vec<Rule>) {
        if let Some(o) = &self.orders {
            *o.rules.lock().unwrap_or_else(|e| e.into_inner()) = Some(rules);
            o.ring();
        }
    }
}

impl Drop for Watch {
    /// (The thread is not waited for: it may be reading a disk that wakes up. It tells nothing more.)
    fn drop(&mut self) {
        if let Some(o) = &self.orders {
            o.stop.store(true, Relaxed);
            o.ring();
        }
    }
}

impl Orders {
    fn ring(&self) {
        unsafe {
            let _ = SetEvent(self.bell.0);
        }
    }
}

/// The window that was in front the last time, and what its program is: nothing is asked again while it stays there.
struct Face {
    hwnd: isize,
    owner: u32,
    pid: u32,
    verdict: Verdict,
    facts: Facts,
    /// An overlay.
    over: bool,
    /// Found the first time it is needed.
    name: Option<String>,
}

/// What is kept of the game followed.
struct Followed {
    pid: u32,
    owner: u32,
    facts: Facts,
    /// To be told of its end; None when Windows does not allow it.
    process: Option<Handle>,
}

struct Watcher<F: Fn(Seen)> {
    orders: Arc<Orders>,
    tell: F,
    known: Known,
    /// When the stores were read, and the programs met since the start.
    read_at: Instant,
    met: HashSet<PathBuf>,
    /// What the folder of a program says of it.
    beside: HashMap<PathBuf, Option<String>>,
    mind: Mind,
    face: Option<Face>,
    followed: Option<Followed>,
    begin: Instant,
}

/// The second look, for what Windows tells nobody: a window that becomes full screen, another one made in its place.
const SLOW: u32 = 2000;
/// The same when what is in front cannot be a game and none is open: only in case a change was missed.
const IDLE: u32 = 10_000;

thread_local! {
    /// Something moved since the last look.
    static STIRRED: Cell<bool> = const { Cell::new(true) };
}

unsafe extern "system" fn stirred(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    STIRRED.set(true);
}

impl<F: Fn(Seen)> Watcher<F> {
    fn new(orders: Arc<Orders>, rules: Vec<Rule>, tell: F) -> Self {
        let now = Instant::now();
        let known = Known { rules, stores: Stores::read() };
        Watcher {
            orders,
            tell,
            known,
            read_at: now,
            met: HashSet::new(),
            beside: HashMap::new(),
            mind: Mind::default(),
            face: None,
            followed: None,
            begin: now,
        }
    }

    fn run(mut self) {
        unsafe {
            // (sizes in real pixels, whatever the rest of the program does)
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let hook = |from, to| SetWinEventHook(from, to, None, Some(stirred), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
            let hooks = [hook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND), hook(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND)];
            let (mut timer, mut pace) = (0, 0);
            while !self.orders.stop.load(Relaxed) {
                if STIRRED.replace(false) {
                    self.look();
                    if self.pace() != pace {
                        pace = self.pace();
                        timer = SetCoalescableTimer(None, timer, pace, None, pace / 3);
                    }
                }
                // asleep until: an order, the end of the game, an event of Windows, the timer
                let mut on = vec![self.orders.bell.0];
                on.extend(self.followed.as_ref().and_then(|f| f.process.as_ref()).map(|h| h.0));
                let wait = self.mind.next(self.now()).map_or(INFINITE, |ms| ms as u32 + 5);
                let r = MsgWaitForMultipleObjectsEx(Some(&on), wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
                if r == WAIT_FAILED {
                    std::thread::sleep(Duration::from_millis(SEEK));
                }
                if r.0 != WAIT_OBJECT_0.0 + on.len() as u32 {
                    STIRRED.set(true);
                }
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    if m.message == WM_TIMER {
                        STIRRED.set(true);
                    }
                    DispatchMessageW(&m);
                }
                let rules = self.orders.rules.lock().unwrap_or_else(|e| e.into_inner()).take();
                if let Some(r) = rules {
                    self.new_rules(r);
                }
            }
            for h in hooks {
                let _ = UnhookWinEvent(h);
            }
            if timer != 0 {
                let _ = KillTimer(None, timer);
            }
        }
    }

    fn now(&self) -> u64 {
        self.begin.elapsed().as_millis() as u64
    }

    fn pace(&self) -> u32 {
        #[cfg(any(test, feature = "test-hook"))]
        if std::env::var("PLUME_REPLAY_FRONT").as_deref() == Ok("top") {
            return 100;
        }
        let nothing = self.followed.is_none() && self.face.as_ref().is_some_and(|f| f.verdict == Verdict::Never);
        if nothing { IDLE } else { SLOW }
    }

    fn tell(&self, s: Seen) {
        if !self.orders.stop.load(Relaxed) {
            (self.tell)(s);
        }
    }

    fn new_rules(&mut self, rules: Vec<Rule>) {
        self.known.rules = rules;
        if let Some(f) = &mut self.face {
            f.verdict = judge(&f.facts, &self.known);
            f.name = None;
        }
        if self.followed.as_ref().is_some_and(|f| matches!(judge(&f.facts, &self.known), Verdict::Never | Verdict::Maybe)) {
            self.followed = None;
            if let Some(s) = self.mind.forget() {
                self.tell(s);
            }
        }
        if self.mind.unknown.as_ref().and_then(|u| self.known.rule(&u.exe)).is_some_and(|r| !r.take)
            && let Some(s) = self.mind.refuse()
        {
            self.tell(s);
        }
        STIRRED.set(true);
    }

    fn look(&mut self) {
        let front = in_front();
        let still = self.still(front);
        if still == Still::Ended {
            self.face = None;
        }
        let mut front = self.front(front);
        // a question about a program that is closed is not left there, whatever came in front since
        if front == Front::Nothing && self.mind.unknown.as_ref().is_some_and(|u| !there(HWND(u.hwnd as _))) {
            front = Front::Other;
        }
        // the person has just said, in Plume Replay's own window, that the program asked about is a game
        if front == Front::Nothing
            && let (Some(u), Some(face)) = (&self.mind.unknown, &self.face)
            && face.pid == u.pid
            && face.verdict == Verdict::Game
        {
            front = Front::Game(u.clone());
        }
        let told = self.mind.look(self.now(), still, front);
        match &self.mind.game {
            None => self.followed = None,
            Some(f) => {
                let pid = f.game.pid;
                if self.followed.as_ref().is_none_or(|k| k.pid != pid)
                    && let Some(face) = self.face.as_ref().filter(|face| face.pid == pid)
                {
                    let owner = owner_of(HWND(f.game.hwnd as _));
                    self.followed = Some(Followed { pid, owner, facts: face.facts.clone(), process: open(pid).filter(|h| h.1).map(|h| h.0) });
                }
            }
        }
        for s in told {
            self.tell(s);
        }
    }

    /// What became of the game followed.
    fn still(&self, front: HWND) -> Still {
        let (Some(f), Some(Followed { owner, process, .. })) = (&self.mind.game, &self.followed) else { return Still::Lost };
        if process.as_ref().is_some_and(|h| unsafe { WaitForSingleObject(h.0, 0) } == WAIT_OBJECT_0) {
            return Still::Ended;
        }
        let now = HWND(f.game.hwnd as _);
        let there = owner_of(now) == *owner && there(now);
        if there && (front == now || owner_of(front) != *owner) {
            return Still::Here { hwnd: f.game.hwnd, hidden: unsafe { IsIconic(now).as_bool() } || (front != now && cloaked(now)) };
        }
        let (now, all) = if there { (Some(read(now)), vec![]) } else { (None, windows_of(f.game.pid)) };
        let front = Some(read(front)).filter(|w| w.pid == f.game.pid);
        pick(front.as_ref(), now.as_ref(), &all).map_or(Still::Lost, |w| Still::Here { hwnd: w.hwnd, hidden: w.hidden })
    }

    fn front(&mut self, hwnd: HWND) -> Front {
        let owner = owner_of(hwnd);
        if owner == 0 || owner == unsafe { GetCurrentProcessId() } {
            return Front::Nothing;
        }
        let same = self.face.as_ref().is_some_and(|f| f.hwnd == hwnd.0 as isize && f.owner == owner);
        // most looks end here: nothing moved, and nearly nothing was asked
        if let (true, Some(f)) = (same, &self.face) {
            if self.mind.game.as_ref().is_some_and(|g| g.game.hwnd == f.hwnd && g.game.pid == f.pid) {
                return Front::Game(self.followed_now());
            }
            if f.verdict == Verdict::Never || (f.verdict == Verdict::Maybe && !fills(hwnd)) {
                return if f.over { Front::Nothing } else { Front::Other };
            }
        }
        let w = read(hwnd);
        if passing(&w.class) {
            return Front::Nothing;
        }
        let kept = self.mind.game.as_ref().is_some_and(|f| f.game.pid == w.pid || (w.pid == 0 && f.game.hwnd == w.hwnd));
        if w.pid == 0 && !kept {
            return Front::Other;
        }
        if !same {
            let Some(face) = self.meet(&w) else { return Front::Nothing };
            if face.verdict == Verdict::Never && w.over && !kept {
                // (an overlay: it is not remembered, the game is under it)
                return Front::Nothing;
            }
            self.face = Some(face);
        }
        if kept {
            // the game followed, whatever window it puts in front
            return Front::Game(self.followed_now());
        }
        let Some(face) = &mut self.face else { return Front::Other };
        let game = face.verdict == Verdict::Game;
        let window = match face.verdict {
            Verdict::Never => None,
            _ if game && !solid(&w) => pick(None, None, &windows_of(w.pid)).map(|w| w.hwnd),
            _ if game || w.fills && solid(&w) && !w.over => Some(w.hwnd),
            _ => None,
        };
        let Some(hwnd) = window else { return if w.over { Front::Nothing } else { Front::Other } };
        let (facts, known) = (&face.facts, &self.known);
        let name = face.name.get_or_insert_with(|| best_name(facts, known, || facts.path.as_deref().map_or([None, None], written))).clone();
        let g = Game { hwnd, pid: w.pid, exe: face.facts.exe.clone(), name };
        if game { Front::Game(g) } else { Front::Full(g) }
    }

    /// The game followed, by the name the person gives it today.
    fn followed_now(&self) -> Game {
        let mut g = self.mind.game.as_ref().map(|f| f.game.clone()).unwrap_or_default();
        if let Some(n) = self.known.rule(&g.exe).and_then(|r| given(&r.name)) {
            g.name = n;
        }
        g
    }

    /// A window that was not in front the last time.
    fn meet(&mut self, w: &Win) -> Option<Face> {
        let pid = if w.pid == 0 { w.owner } else { w.pid };
        let (exe, path) = program(pid)?;
        let mut facts = Facts { exe, path, class: w.class.clone(), title: w.title.clone(), beside: None };
        let mut verdict = judge(&facts, &self.known);
        if verdict == Verdict::Maybe
            && let Some(p) = &facts.path
        {
            // it may have been installed since the stores were read
            if self.met.insert(p.clone()) && self.read_at.elapsed() > Duration::from_secs(5) {
                self.known.stores = Stores::read();
                self.read_at = Instant::now();
            }
            facts.beside = self.beside.entry(p.clone()).or_insert_with(|| stores::beside(p)).clone();
            verdict = judge(&facts, &self.known);
        }
        Some(Face { hwnd: w.hwnd, owner: w.owner, pid, verdict, facts, over: w.over, name: None })
    }
}

/// Windows' own that come in front while another window is chosen: they say nothing of what is played.
fn passing(class: &str) -> bool {
    matches!(
        class,
        "ForegroundStaging"
            | "XamlExplorerHostIslandWindow"
            | "MultitaskingViewFrame"
            | "TaskSwitcherWnd"
            | "TaskSwitcherOverlayWnd"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "NotifyIconOverflowWindow"
            | "TopLevelWindowForOverflowXamlIsland"
            | "Ghost"
    )
}

// ---- the programs that are open ----

/// The programs that have a window open now, except Windows' own and Plume's: to choose a game among them.
pub fn running() -> Vec<Game> {
    #[cfg(feature = "test-hook")]
    if std::env::var("PLUME_REPLAY_WATCH").as_deref() == Ok("off") {
        return made_up();
    }
    let mut windows = vec![];
    each_window(|h| {
        let shown = unsafe { IsWindowVisible(h).as_bool() && GetWindow(h, GW_OWNER).is_err() };
        if shown && owner_of(h) != unsafe { GetCurrentProcessId() } {
            let w = read(h);
            let iconic = unsafe { IsIconic(h).as_bool() };
            if w.pid != 0 && !w.tool && !w.title.trim().is_empty() && (iconic || !w.hidden) && w.w > 100 && w.h > 100 {
                windows.push(w);
            }
        }
    });
    let known = Known { rules: vec![], stores: Stores::read() };
    let mut out: Vec<Game> = vec![];
    // (the largest window of each says its title)
    windows.sort_by_key(|w| -area(w));
    for w in windows {
        let Some((exe, path)) = program(w.pid) else { continue };
        if plume(stem(&exe)) || path.as_deref().is_some_and(of_windows) || out.iter().any(|g| g.exe == exe) {
            continue;
        }
        let beside = path.as_deref().filter(|p| known.stores.name_of(p).is_none()).and_then(stores::beside);
        let f = Facts { exe, path, class: w.class, title: w.title, beside };
        let name = best_name(&f, &known, || f.path.as_deref().map_or([None, None], written));
        out.push(Game { hwnd: w.hwnd, pid: w.pid, exe: f.exe, name });
    }
    out.sort_by_key(|g| g.name.to_lowercase());
    out
}

/// The tests look at none of the person's programs: some that do not exist, to draw the menu.
#[cfg(feature = "test-hook")]
fn made_up() -> Vec<Game> {
    if std::env::var_os("PLUME_REPLAY_SAMPLE").is_none() {
        return vec![];
    }
    let one = |(i, (name, exe)): (usize, (&str, &str))| Game { hwnd: 0, pid: 100 + i as u32, exe: exe.into(), name: name.into() };
    [("Harbour Lights", "harbour.exe"), ("Moon Garden", "moongarden-win64-shipping.exe"), ("Paper Rally", "rally.exe"), ("Sheet Music Editor", "sheets.exe")]
        .into_iter()
        .enumerate()
        .map(one)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(games: &[(&str, &str)], marked: &[(&str, bool)], rules: &[(&str, &str, bool)]) -> Known {
        Known {
            rules: rules.iter().map(|r| Rule { exe: r.0.into(), name: r.1.into(), take: r.2 }).collect(),
            stores: Stores { games: games.iter().map(|g| (g.0.into(), g.1.into())).collect(), marked: marked.iter().map(|m| (m.0.into(), m.1)).collect() },
        }
    }

    fn facts(path: &str, class: &str, title: &str) -> Facts {
        let p = PathBuf::from(path);
        Facts { exe: p.file_name().unwrap().to_string_lossy().to_lowercase(), path: Some(p), class: class.into(), title: title.into(), beside: None }
    }

    fn is(path: &str, k: &Known) -> Verdict {
        judge(&facts(path, "", ""), k)
    }

    #[test]
    fn what_a_program_is() {
        let k =
            known(&[(r"D:\Steam\steamapps\common\Far", "Far")], &[(r"C:\Old\old.exe", true), (r"C:\Tool\tool.exe", false), (r"C:\Web\chrome.exe", true)], &[]);
        for (path, v) in [
            (r"D:\Steam\steamapps\common\Far\bin\Far.exe", Verdict::Game),
            // what comes with a game
            (r"D:\Steam\steamapps\common\Far\FarLauncher.exe", Verdict::Never),
            (r"D:\Steam\steamapps\common\Far\UnityCrashHandler64.exe", Verdict::Never),
            (r"D:\Steam\steamapps\common\Far\start_protected_game.exe", Verdict::Never),
            (r"D:\Steam\steamapps\common\Far\_CommonRedist\vcredist_x64.exe", Verdict::Never),
            (r"D:\Steam\steamapps\common\Far\Signal.exe", Verdict::Game),
            (r"D:\Steam\steamapps\common\Far\obs64.exe", Verdict::Never),
            (r"C:\Apps\Signal.exe", Verdict::Never),
            // Windows' own list of games; the Game Bar used once says nothing (another computer, a film): it is asked
            (r"C:\Old\old.exe", Verdict::Game),
            (r"C:\Tool\tool.exe", Verdict::Maybe),
            (r"C:\Web\chrome.exe", Verdict::Never),
            // known by name
            (r"C:\X\FiveM_b3095_GTAProcess.exe", Verdict::Game),
            (r"C:\X\FiveM_cl2_b2944_GTAProcess.exe", Verdict::Game),
            (r"C:\X\FiveM_GTAProcess.exe", Verdict::Game),
            (r"C:\X\FiveM_ChromeBrowser.exe", Verdict::Maybe),
            (r"C:\X\FiveM.exe", Verdict::Never),
            (r"C:\X\RobloxPlayerBeta.exe", Verdict::Game),
            (r"C:\X\RobloxStudioBeta.exe", Verdict::Never),
            (r"C:\X\pcsx2-qtx64-avx2.exe", Verdict::Game),
            (r"C:\Riot Games\League of Legends\LeagueClientUx.exe", Verdict::Never),
            (r"C:\Riot Games\League of Legends\Game\League of Legends.exe", Verdict::Game),
            // Plume's, Windows', a screen saver, and one nobody knows
            (r"C:\X\plume-cut.exe", Verdict::Never),
            (r"C:\Windows\System32\anything.exe", Verdict::Never),
            (r"C:\X\stars.scr", Verdict::Never),
            (r"C:\X\moon.exe", Verdict::Maybe),
        ] {
            assert_eq!(is(path, &k), v, "{path}");
        }
        assert_eq!(judge(&Facts { beside: Some("Racer".into()), ..facts(r"D:\R\racer.exe", "", "") }, &k), Verdict::Game, "its folder says it");
        assert_eq!(judge(&Facts::default(), &k), Verdict::Never);
    }

    #[test]
    fn java_is_a_game_by_its_window() {
        let k = Known::default();
        let java = |class: &str, title: &str| facts(r"C:\Users\x\.any\jre\bin\javaw.exe", class, title);
        assert_eq!(judge(&java("GLFW30", "Minecraft 1.21.4"), &k), Verdict::Game);
        assert_eq!(judge(&java("LWJGL", "Minecraft 1.8.9"), &k), Verdict::Game);
        assert_eq!(judge(&java("SunAwtFrame", "A launcher"), &k), Verdict::Maybe);
        assert_eq!(best_name(&java("GLFW30", "Minecraft* 1.21.4 - Multiplayer"), &k, || [None, None]), "Minecraft");
        // one that a store installed with a Java of its own
        let k = known(&[(r"D:\G\Star", "Star")], &[], &[]);
        let f = facts(r"D:\G\Star\jre\bin\java.exe", "SunAwtFrame", "Star 0.98 settings");
        assert_eq!((judge(&f, &k), best_name(&f, &k, || [None, None]).as_str()), (Verdict::Game, "Star"));
        assert_eq!(best_name(&java("GLFW30", "Little Voxels"), &k, || [Some("OpenJDK Platform 21".into()), None]), "Little Voxels");
    }

    #[test]
    fn the_person_has_the_last_word() {
        let store = [(r"D:\G\Far", "Far")];
        let k = known(&store, &[], &[("far.exe", "", false), ("chrome.exe", "Chrome Dino", true)]);
        assert_eq!((is(r"D:\G\Far\far.exe", &k), is(r"C:\Web\chrome.exe", &k)), (Verdict::Never, Verdict::Game));
        assert_eq!(best_name(&facts(r"C:\Web\chrome.exe", "", ""), &k, || [None, None]), "Chrome Dino");
    }

    #[test]
    fn the_name_people_know() {
        let k = known(&[(r"D:\G\Far", "Far™  Away® 2")], &[], &[]);
        let name =
            |path: &str, title: &str, a: Option<&str>, b: Option<&str>| best_name(&facts(path, "", title), &k, || [a.map(String::from), b.map(String::from)]);
        assert_eq!(name(r"D:\G\Far\x.exe", "t", Some("Other"), None), "Far Away 2");
        assert_eq!(name(r"C:\X\cs2.exe", "", Some("Other"), None), "Counter-Strike 2");
        assert_eq!(name(r"C:\X\Moon.exe", "Moon - level 3", Some("Moon Base"), Some("The Moon")), "Moon Base");
        assert_eq!(name(r"C:\X\Moon.exe", "", Some("BootstrapPackagedGame"), Some("The Moon")), "The Moon");
        // nothing in the file: the folder, then the title, then the program
        assert_eq!(name(r"D:\Moon Base\Moon\Binaries\Win64\m.exe", "t", Some("Unreal Engine"), Some(" ")), "Moon");
        assert_eq!(name(r"D:\m.exe", "Moon Base", Some("Unity"), Some("1.0.0")), "Moon Base");
        assert_eq!(name(r"D:\MoonBase-Win64-Shipping.exe", "", None, None), "MoonBase");
        // what a store or the person says is taken as it is: a game can be called "140", or "Game"
        let k = known(&[(r"D:\G\140", "140")], &[], &[("x.exe", "Game", true)]);
        assert_eq!(best_name(&facts(r"D:\G\140\main.exe", "", ""), &k, || [None, None]), "140");
        assert_eq!(best_name(&facts(r"D:\x.exe", "", ""), &k, || [None, None]), "Game");
        let long = "é".repeat(200);
        assert_eq!(name(r"D:\m.exe", "", Some(&long), None).chars().count(), 60);
        assert_eq!(clean(" A\n\tB (TM) "), "A B");
    }

    #[test]
    fn lists_are_written_as_they_are_compared() {
        for n in GAMES.iter().map(|g| g.0).chain(NEVER.iter().copied()).chain(BESIDE) {
            assert_eq!(n, n.trim().to_lowercase(), "small letters");
            assert!(!n.ends_with(".exe") && !n.trim_end_matches('*').contains('*'), "{n}");
        }
        assert!(WORDS.iter().all(|w| NEVER.contains(w)));
        for (n, _) in GAMES {
            let n = n.trim_end_matches('*');
            assert!(!NEVER.iter().any(|p| is_like(n, p)) && !BESIDE.iter().any(|p| n.contains(p)), "{n} is said to be a game and never one");
        }
    }

    fn win(hwnd: isize, w: i32, h: i32) -> Win {
        Win { hwnd, w, h, shown: true, class: "Any".into(), ..Default::default() }
    }

    #[test]
    fn the_window_of_a_game() {
        let (splash, big, other) = (win(1, 500, 300), win(2, 1920, 1080), win(3, 800, 600));
        let at = |f: Option<&Win>, n: Option<&Win>, all: &[Win]| pick(f, n, all).map(|w| w.hwnd);
        assert_eq!(at(Some(&splash), None, std::slice::from_ref(&splash)), None, "a splash screen starts nothing");
        assert_eq!(at(Some(&splash), None, &[splash.clone(), other.clone(), big.clone()]), Some(2), "the largest");
        assert_eq!(at(Some(&big), Some(&other), &[]), Some(2), "a larger one comes in front");
        assert_eq!(at(Some(&other), Some(&big), &[]), Some(2), "a small one in front changes nothing");
        assert_eq!(at(Some(&win(4, 1920, 1080)), Some(&big), &[]), Some(4), "as large, and in front");
        for bad in [Win { tool: true, ..big.clone() }, Win { shown: false, ..big.clone() }, Win { class: "ConsoleWindowClass".into(), ..big.clone() }] {
            assert!(!solid(&bad));
        }
        let away = Win { hidden: true, ..big };
        assert_eq!(at(None, None, &[away.clone(), other]), Some(3), "one that is on the screen first");
        assert_eq!(at(None, None, &[away]), Some(2));
        let r = |l, t, r, b| RECT { left: l, top: t, right: r, bottom: b };
        let screen = r(1920, 0, 3840, 1080);
        assert!(covers(&r(1920, 0, 3840, 1081), &screen) && !covers(&r(1920, 0, 3840, 1040), &screen) && !covers(&r(0, 0, 1920, 1080), &screen));
        assert!(!covers(&RECT::default(), &RECT::default()));
    }

    /// Taken for an overlay, it would leave the question about a program that is closed, and its game "in front".
    #[test]
    fn the_desktop_is_no_overlay() {
        let d = read(unsafe { GetShellWindow() });
        assert!(!d.over, "{}", d.class);
    }

    // ---- what is told ----

    fn game(pid: u32, hwnd: isize) -> Game {
        Game { hwnd, pid, exe: format!("g{pid}.exe"), name: format!("Game {pid}") }
    }

    fn here(hwnd: isize) -> Still {
        Still::Here { hwnd, hidden: false }
    }

    const DOWN: Still = Still::Here { hwnd: 10, hidden: true };

    /// A game that is in front, told.
    fn playing() -> Mind {
        let mut m = Mind::default();
        assert_eq!(m.look(0, Still::Lost, Front::Game(game(1, 10))), [Seen::Game(game(1, 10))]);
        m
    }

    #[test]
    fn the_same_thing_is_told_once() {
        let mut m = playing();
        for t in 1..50 {
            assert_eq!(m.look(t * 2000, here(10), Front::Game(game(1, 10))), []);
        }
        assert_eq!(m.next(100_000), None, "nothing to wait for");
    }

    #[test]
    fn alt_tab() {
        let mut m = playing();
        // through and back at once: nothing is told
        assert_eq!(m.look(1000, here(10), Front::Other), []);
        assert_eq!(m.next(1000), Some(PASSING));
        assert_eq!(m.look(1500, here(10), Front::Game(game(1, 10))), []);
        // to stay
        assert_eq!(m.look(2000, here(10), Front::Other), []);
        assert_eq!(m.look(2800, here(10), Front::Other), [Seen::Away(false)]);
        assert_eq!(m.look(2900, here(10), Front::Other), []);
        assert_eq!(m.next(2900), None);
        // an hour later
        assert_eq!(m.look(3_600_000, here(10), Front::Game(game(1, 10))), [Seen::Game(game(1, 10))]);
    }

    #[test]
    fn overlays_and_our_own_window_change_nothing() {
        let mut m = playing();
        for t in 1..20 {
            assert_eq!(m.look(t * 1000, here(10), Front::Nothing), []);
            assert_eq!(m.next(t * 1000), None);
        }
        assert_eq!(m.look(30_000, here(10), Front::Game(game(1, 10))), []);
    }

    #[test]
    fn put_away_in_the_taskbar_for_an_hour() {
        let mut m = playing();
        assert_eq!(m.look(1000, DOWN, Front::Other), []);
        assert_eq!(m.look(1800, DOWN, Front::Other), [Seen::Away(true)]);
        assert_eq!(m.look(5000, DOWN, Front::Nothing), []);
        assert_eq!(m.look(3_600_000, here(10), Front::Game(game(1, 10))), [Seen::Game(game(1, 10))]);
        // left behind another window first, then put away
        m.look(3_601_000, here(10), Front::Other);
        assert_eq!(m.look(3_602_000, here(10), Front::Other), [Seen::Away(false)]);
        m.look(3_603_000, DOWN, Front::Other);
        assert_eq!(m.look(3_604_000, DOWN, Front::Other), [Seen::Away(true)]);
        // back on the screen without being in front: it is kept again
        assert_eq!(m.look(3_605_000, here(10), Front::Other), [Seen::Game(game(1, 10))]);
        assert_eq!(m.look(3_606_000, here(10), Front::Other), [Seen::Away(false)]);
    }

    #[test]
    fn closed_or_crashed() {
        let mut m = playing();
        assert_eq!(m.look(1000, Still::Ended, Front::Other), [Seen::Gone]);
        assert_eq!(m.look(3000, Still::Lost, Front::Other), []);
        // started again: another process
        assert_eq!(m.look(9000, Still::Lost, Front::Game(game(2, 20))), [Seen::Game(game(2, 20))]);
        // its last window is still seen in front as it ends
        assert_eq!(m.look(9500, Still::Ended, Front::Game(game(2, 20))), [Seen::Gone]);
        assert_eq!(m.look(9600, Still::Lost, Front::Nothing), []);
    }

    #[test]
    fn a_window_made_again() {
        let mut m = playing();
        // at another size, at once
        assert_eq!(m.look(1000, here(11), Front::Game(game(1, 10))), [Seen::Game(game(1, 11))]);
        assert_eq!(m.look(1100, here(11), Front::Game(game(1, 11))), []);
        // after a moment without any
        assert_eq!(m.look(2000, Still::Lost, Front::Other), []);
        assert_eq!(m.next(2000), Some(SEEK));
        assert_eq!(m.look(4000, here(12), Front::Game(game(1, 11))), [Seen::Game(game(1, 12))]);
        // while another window is in front: it is told, then that it is behind
        assert_eq!(m.look(5000, here(13), Front::Other), [Seen::Game(game(1, 13))]);
        assert_eq!(m.look(5800, here(13), Front::Other), [Seen::Away(false)]);
        // never made again: closed near the clock, its program goes on
        assert_eq!(m.look(10_000, Still::Lost, Front::Other), []);
        assert_eq!(m.look(12_000, Still::Lost, Front::Other), []);
        assert_eq!(m.look(13_000, Still::Lost, Front::Other), [Seen::Gone]);
        assert_eq!(m.look(14_000, Still::Lost, Front::Other), []);
    }

    #[test]
    fn a_launcher_then_its_game_then_another_game() {
        let mut m = Mind::default();
        assert_eq!(m.look(0, Still::Lost, Front::Other), []);
        assert_eq!(m.look(60_000, Still::Lost, Front::Game(game(1, 10))), [Seen::Game(game(1, 10))]);
        assert_eq!(m.look(70_000, here(10), Front::Game(game(2, 20))), [Seen::Game(game(2, 20))]);
        // the first one is not followed any more: what becomes of the second counts
        assert_eq!(m.look(80_000, Still::Ended, Front::Game(game(1, 10))), [Seen::Gone, Seen::Game(game(1, 10))]);
    }

    #[test]
    fn a_program_nobody_knows_fills_the_screen() {
        let mut m = Mind::default();
        // for a moment only: nothing is asked
        assert_eq!(m.look(0, Still::Lost, Front::Full(game(5, 50))), []);
        assert_eq!(m.next(0), Some(FULL));
        assert_eq!(m.look(1000, Still::Lost, Front::Other), []);
        assert_eq!(m.look(5000, Still::Lost, Front::Full(game(5, 50))), []);
        assert_eq!(m.look(7000, Still::Lost, Front::Full(game(5, 50))), [Seen::Unknown(game(5, 50))]);
        assert_eq!(m.look(9000, Still::Lost, Front::Full(game(5, 50))), []);
        assert_eq!(m.next(9000), None);
        // Plume Replay comes in front to answer: the question stays, and the answer is a game
        assert_eq!(m.look(10_000, Still::Lost, Front::Nothing), []);
        assert_eq!(m.look(11_000, Still::Lost, Front::Game(game(5, 50))), [Seen::Game(game(5, 50))]);
        // left without an answer
        let mut m = Mind::default();
        m.look(0, Still::Lost, Front::Full(game(5, 50)));
        m.look(2000, Still::Lost, Front::Full(game(5, 50)));
        m.look(3000, Still::Lost, Front::Other);
        assert_eq!(m.next(3000), Some(PASSING));
        assert_eq!(m.look(3000 + PASSING, Still::Lost, Front::Other), [Seen::Away(false)]);
        assert_eq!(m.next(9000), None);
    }

    #[test]
    fn a_rule_that_says_never() {
        // of the program asked about: the question goes
        let mut m = Mind::default();
        m.look(0, Still::Lost, Front::Full(game(5, 50)));
        assert_eq!(m.refuse(), None);
        m.look(FULL, Still::Lost, Front::Full(game(5, 50)));
        assert_eq!(m.refuse(), Some(Seen::Away(false)));
        assert_eq!(m.look(9000, Still::Lost, Front::Nothing), []);
        // of the game being played
        let mut m = playing();
        assert_eq!(m.forget(), Some(Seen::Gone));
        assert_eq!(m.forget(), None);
        assert_eq!(m.look(100, Still::Lost, Front::Other), []);
        // a new name for the game being played is told
        let mut m = playing();
        let g = Game { name: "Mine".into(), ..game(1, 10) };
        assert_eq!(m.look(100, here(10), Front::Game(g.clone())), [Seen::Game(g.clone())]);
        assert_eq!(m.look(200, here(10), Front::Game(g)), []);
    }

    /// No state of what is waited for makes the thread turn without rest.
    #[test]
    fn it_always_sleeps() {
        let stills = [here(10), here(11), DOWN, Still::Lost, Still::Ended];
        let fronts = [Front::Nothing, Front::Other, Front::Game(game(1, 10)), Front::Game(game(2, 20)), Front::Full(game(5, 50)), Front::Full(game(6, 60))];
        let (mut m, mut now, mut n, mut last) = (Mind::default(), 0, 7u32, None);
        for _ in 0..20_000 {
            n = n.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let (s, f) = (stills[(n >> 16) as usize % stills.len()], &fronts[(n >> 20) as usize % fronts.len()]);
            // the same view until nothing is waited for any more
            let mut looks = 0;
            loop {
                for told in m.look(now, s, f.clone()) {
                    assert!(last.as_ref() != Some(&told) || matches!(told, Seen::Away(_)), "told twice: {told:?}");
                    last = Some(told);
                }
                let Some(ms) = m.next(now).filter(|_| n >> 28 & 1 == 0) else { break };
                now += ms.max(1);
                looks += 1;
                assert!(looks < 40, "it never settles: {s:?} {f:?}");
            }
            now += (n >> 8 & 1023) as u64;
        }
    }

    // ---- the real PC: counts only, run by hand ----

    /// `cargo test -- --ignored --nocapture real_pc`
    #[test]
    #[ignore]
    fn real_pc_programs() {
        let t = Instant::now();
        let r = running();
        println!("programs with a window: {}, {:.1} ms", r.len(), t.elapsed().as_secs_f64() * 1000.0);
        println!(
            "names: {} empty, {} longer than 60, {} the same as their program",
            r.iter().filter(|g| g.name.is_empty()).count(),
            r.iter().filter(|g| g.name.chars().count() > 60).count(),
            r.iter().filter(|g| g.name.eq_ignore_ascii_case(stem(&g.exe))).count()
        );
        let k = Known { rules: vec![], stores: Stores::read() };
        let mut n = [0; 3];
        for g in &r {
            let w = read(HWND(g.hwnd as _));
            let (exe, path) = program(g.pid).unwrap();
            n[judge(&Facts { exe, path, class: w.class, title: w.title, beside: None }, &k) as usize] += 1;
        }
        println!("never {}, games {}, not known {}", n[0], n[1], n[2]);
        // what Windows took for a game, and what we say of it
        let mut n = [0; 3];
        for (p, _) in &k.stores.marked {
            n[judge(&Facts { exe: p.file_name().unwrap().to_string_lossy().to_lowercase(), path: Some(p.clone()), ..Default::default() }, &k) as usize] += 1;
        }
        println!("marked by Windows: never {}, games {}, not known {}", n[0], n[1], n[2]);
    }

    /// The time the watch takes on this PC for 30 seconds, as it is used now; then how fast it ends.
    #[test]
    #[ignore]
    fn real_pc_cost() {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn QueryProcessCycleTime(process: HANDLE, cycles: *mut u64) -> BOOL;
        }
        // (Windows counts the time of a process by steps of 15 ms: too coarse. Its cycles are exact.)
        let cycles = || unsafe {
            let mut n = 0u64;
            let _ = QueryProcessCycleTime(windows::Win32::System::Threading::GetCurrentProcess(), &mut n);
            n as f64
        };
        let (a, t) = (cycles(), Instant::now());
        while t.elapsed() < Duration::from_millis(200) {}
        let a_ms = (cycles() - a) / 200.0;
        let used = || cycles() / a_ms;
        let (told, looks) = (Arc::new(Mutex::new(0)), 30);
        let before = used();
        std::thread::sleep(Duration::from_secs(looks));
        println!("{looks} s without it: {:.3} ms of processor", used() - before);
        let n = told.clone();
        let (at, before) = (Instant::now(), used());
        let w = Watch::start(vec![], move |_| *n.lock().unwrap() += 1);
        std::thread::sleep(Duration::from_secs(2));
        println!("the start: {:.1} ms of processor", used() - before);
        let before = used();
        std::thread::sleep(Duration::from_secs(looks));
        println!("{looks} s: {:.3} ms of processor, {} things told in all", used() - before, told.lock().unwrap());
        let orders = Arc::downgrade(w.orders.as_ref().unwrap());
        let end = Instant::now();
        drop(w);
        while orders.strong_count() > 0 {
            std::thread::sleep(Duration::from_micros(200));
        }
        println!("ended in {:.1} ms (after {:.0} s)", end.elapsed().as_secs_f64() * 1000.0, at.elapsed().as_secs_f64());
    }

    /// Says what the watch tells, for a script that opens and moves windows of its own on an invisible desktop, until
    /// nothing comes any more on its input. "take x.exe" and "never x.exe" there are what the person says.
    #[test]
    #[ignore]
    fn told_to_a_script() {
        let begin = Instant::now();
        let w = Watch::start(vec![], move |s| {
            let words = match s {
                Seen::Game(g) => format!("game {} {:x} {}", g.exe, g.hwnd, g.name),
                Seen::Unknown(g) => format!("unknown {} {:x} {}", g.exe, g.hwnd, g.name),
                Seen::Away(h) => format!("away {h}"),
                Seen::Gone => "gone".into(),
            };
            println!("TOLD {} {words}", begin.elapsed().as_millis());
        });
        let mut rules = vec![];
        for l in std::io::stdin().lines().map_while(Result::ok) {
            if let Some((say, exe)) = l.trim().split_once(' ') {
                rules.retain(|r: &Rule| r.exe != exe);
                rules.push(Rule { exe: exe.into(), name: String::new(), take: say == "take" });
                w.rules(rules.clone());
            }
        }
    }
}
