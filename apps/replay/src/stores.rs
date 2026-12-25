//! What the game stores of this PC know: the folder and the name of each game they installed (Steam, Epic Games, GOG…),
//! read from their own files and from the registry. Nothing is asked online.
//!
//! Where each one writes it: Steam `libraryfolders.vdf` and `appmanifest_*.acf`; Epic Games a JSON file per game; GOG,
//! Ubisoft, EA and Rockstar a key per game; Battle.net the list of programs to uninstall; Riot a small YAML file per
//! game; Xbox the folder named by `.GamingRoot` at the root of a disk, with a `MicrosoftGame.config` in each game.

use std::path::{Path, PathBuf};
use windows::{
    Win32::{
        Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS},
        Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives},
        System::Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW},
    },
    core::{HSTRING, PWSTR},
};

/// The games installed by the stores.
#[derive(Default)]
pub struct Stores {
    /// The folder of each game and its name.
    pub games: Vec<(PathBuf, String)>,
    /// The programs Windows itself took for games: the file, and whether it is on Windows' own list of games (otherwise
    /// the Game Bar was only used in it once: a browser can be there).
    pub marked: Vec<(PathBuf, bool)>,
}

impl Stores {
    /// Reads them all (a few milliseconds: for a worker thread).
    pub fn read() -> Stores {
        let mut games = vec![];
        for read in [steam, epic, gog, ubisoft, ea, rockstar, battle_net, riot, xbox] {
            read(&mut games);
        }
        let wide = too_wide();
        games.retain(|g| !g.1.trim().is_empty() && narrow(&g.0, &wide));
        Stores { games, marked: marked() }
    }

    /// The game this program file belongs to.
    pub fn name_of(&self, program: &Path) -> Option<&str> {
        let program = plain(program);
        // (a game inside the folder of another one: the closest folder says it)
        self.games.iter().filter(|g| under(&program, &plain(&g.0))).max_by_key(|g| g.0.as_os_str().len()).map(|g| g.1.as_str())
    }

    /// Did Windows take this program for a game? `true`: it is on its list.
    pub fn marked(&self, program: &Path) -> Option<bool> {
        let program = plain(program);
        self.marked.iter().filter(|m| plain(&m.0) == program).map(|m| m.1).max()
    }
}

// ---- paths ----

/// A path to be compared: small letters, `\` only, none at the end.
pub fn plain(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

/// Both are `plain`.
fn under(file: &str, folder: &str) -> bool {
    !folder.is_empty() && file.strip_prefix(folder).is_some_and(|r| r.starts_with('\\'))
}

/// Folders of Windows and of the person that hold everything: a damaged entry that names one of them (or a whole disk)
/// would make a game of every program.
fn too_wide() -> Vec<String> {
    let mut v: Vec<PathBuf> = ["WINDIR", "ProgramFiles", "ProgramFiles(x86)", "ProgramData", "LOCALAPPDATA", "APPDATA"]
        .iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .collect();
    if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        v.extend(["Desktop", "Documents", "Downloads"].map(|d| home.join(d)));
        v.push(home);
    }
    v.iter().map(|p| plain(p)).collect()
}

fn narrow(folder: &Path, wide: &[String]) -> bool {
    let f = plain(folder);
    let b = f.as_bytes();
    // (on a disk, and not a whole one)
    b.len() > 3 && b[0].is_ascii_alphabetic() && b[1..3] == *b":\\" && !f.contains("\\..") && !wide.iter().any(|w| *w == f || under(w, &f))
}

/// The name of the folder a game is in, those that every game has passed over ("Binaries", "Win64"…).
pub fn folder_name(folder: &Path) -> Option<String> {
    const SAME: [&str; 32] = [
        "bin",
        "bin32",
        "bin64",
        "binaries",
        "win",
        "win32",
        "win64",
        "wingdk",
        "windows",
        "x64",
        "x86",
        "x86_64",
        "64",
        "32",
        "release",
        "retail",
        "shipping",
        "game",
        "games",
        "build",
        "builds",
        "live",
        "client",
        "app",
        "current",
        "content",
        "system",
        "exe",
        "windowsnoeditor",
        "windowsclient",
        "dist",
        "common",
    ];
    let wide = too_wide();
    folder.ancestors().take_while(|a| narrow(a, &wide)).find_map(|a| {
        let n = a.file_name()?.to_string_lossy().trim().to_string();
        let low = n.to_lowercase();
        // ("app-1.0.92", "1.21.4": a version)
        let version = low.trim_start_matches("app-").trim_start_matches("version-").chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | '_' | '-'));
        (!version && !SAME.contains(&low.as_str())).then_some(n)
    })
}

/// A small text file, whatever its encoding; None when it is not there, or far too big to be what it should.
fn read_text(p: &Path) -> Option<String> {
    if std::fs::metadata(p).ok()?.len() > 4 << 20 {
        return None;
    }
    let b = std::fs::read(p).ok()?;
    Some(match b.strip_prefix(&[0xff, 0xfe]) {
        Some(wide) => String::from_utf16_lossy(&wide.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>()),
        None => String::from_utf8_lossy(b.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&b)).into_owned(),
    })
}

fn files_in(dir: &Path) -> impl Iterator<Item = PathBuf> {
    std::fs::read_dir(dir).into_iter().flatten().flatten().map(|f| f.path())
}

fn program_data() -> PathBuf {
    std::env::var_os("ProgramData").map_or_else(|| r"C:\ProgramData".into(), PathBuf::from)
}

// ---- the registry ----

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

impl Key {
    fn open(root: HKEY, path: &str) -> Option<Key> {
        let mut k = HKEY::default();
        unsafe { (RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_READ, &mut k) == ERROR_SUCCESS).then_some(Key(k)) }
    }

    /// The text of a value; None when it is missing, empty or of another kind.
    fn text(&self, name: &str) -> Option<String> {
        let name = HSTRING::from(name);
        let mut buf = vec![0u16; 520];
        loop {
            let mut size = (buf.len() * 2) as u32;
            let r = unsafe { RegGetValueW(self.0, None, &name, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as _), Some(&mut size)) };
            if r == ERROR_MORE_DATA && buf.len() < 1 << 16 {
                buf.resize(buf.len() * 4, 0);
                continue;
            }
            if r != ERROR_SUCCESS {
                return None;
            }
            let n = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
            return Some(String::from_utf16_lossy(&buf[..n])).filter(|s| !s.trim().is_empty());
        }
    }

    /// Its keys: the name of each, and the key.
    fn each(&self) -> Vec<(String, Key)> {
        let mut out = vec![];
        for i in 0.. {
            let mut buf = [0u16; 256];
            let mut n = buf.len() as u32;
            let r = unsafe { RegEnumKeyExW(self.0, i, Some(PWSTR(buf.as_mut_ptr())), &mut n, None, None, None, None) };
            if r != ERROR_SUCCESS {
                break;
            }
            let name = String::from_utf16_lossy(&buf[..n as usize]);
            if let Some(k) = Key::open(self.0, &name) {
                out.push((name, k));
            }
        }
        out
    }
}

/// The keys under `SOFTWARE\<path>`, of the programs of 32 bits then of 64.
fn machine(path: &str) -> Vec<(String, Key)> {
    [r"SOFTWARE\WOW6432Node\", r"SOFTWARE\"].iter().filter_map(|r| Key::open(HKEY_LOCAL_MACHINE, &format!("{r}{path}"))).flat_map(|k| k.each()).collect()
}

type Games = Vec<(PathBuf, String)>;

// ---- Steam ----

fn steam(out: &mut Games) {
    let Some(root) = Key::open(HKEY_CURRENT_USER, r"Software\Valve\Steam").and_then(|k| k.text("SteamPath")) else { return };
    steam_in(Path::new(&root.replace('/', "\\")), out);
}

fn steam_in(root: &Path, out: &mut Games) {
    let list = read_text(&root.join(r"steamapps\libraryfolders.vdf")).or_else(|| read_text(&root.join(r"config\libraryfolders.vdf")));
    let mut libraries = vec![root.to_path_buf()];
    for l in list.map(|t| steam_libraries(&t)).unwrap_or_default() {
        if !libraries.iter().any(|k| plain(k) == plain(&l)) {
            libraries.push(l);
        }
    }
    for l in libraries {
        let apps = l.join("steamapps");
        for f in files_in(&apps) {
            let name = f.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            if name.starts_with("appmanifest_")
                && name.ends_with(".acf")
                && let Some((folder, name)) = read_text(&f).and_then(|t| steam_game(&t))
            {
                out.push((apps.join("common").join(folder), name));
            }
        }
    }
}

/// The folders Steam puts games in (its older files give each path without a block around it).
fn steam_libraries(text: &str) -> Vec<PathBuf> {
    let v = Vdf::read(text);
    let list = v.get("libraryfolders").unwrap_or(&v);
    list.items().filter(|(k, _)| k.parse::<u32>().is_ok()).filter_map(|(_, v)| v.text().or_else(|| v.get("path")?.text())).map(PathBuf::from).collect()
}

/// The folder and the name of a game from its `appmanifest`; None for what is not one.
fn steam_game(text: &str) -> Option<(String, String)> {
    let v = Vdf::read(text);
    let a = v.get("AppState")?;
    let (folder, name) = (a.get("installdir")?.text()?.trim(), a.get("name").and_then(|n| n.text()).unwrap_or("").trim());
    // (one folder name, nothing that would lead elsewhere)
    if folder.is_empty() || folder.contains(['\\', '/', ':']) || folder.chars().all(|c| c == '.') {
        return None;
    }
    let name = if name.is_empty() { folder } else { name };
    (!steam_tool(name)).then(|| (folder.to_string(), name.to_string()))
}

/// What Steam installs like a game and is none.
fn steam_tool(name: &str) -> bool {
    let n = name.to_lowercase();
    // ("Proton 9.0", "Proton Experimental"; games begin with the same word)
    let proton = n.strip_prefix("proton ").is_some_and(|r| {
        r.starts_with(|c: char| c.is_ascii_digit()) || ["experimental", "hotfix", "next", "easyanticheat", "battleye"].iter().any(|k| r.starts_with(k))
    });
    proton
        || ["steamworks common", "steamworks sdk", "steam linux runtime", "steamvr", "wallpaper engine"].iter().any(|t| n.starts_with(t))
        || ["dedicated server", " sdk", "authoring tools", "mod tools"].iter().any(|t| n.ends_with(t))
}

/// Steam's text format: names, each with a text or a block of others. What is damaged is read as far as it goes.
#[derive(Debug, PartialEq)]
enum Vdf {
    Text(String),
    Block(Vec<(String, Vdf)>),
}

impl Vdf {
    fn read(text: &str) -> Vdf {
        // the blocks still open, each with its name (a file that ends too early closes them all)
        let mut open: Vec<(String, Vec<(String, Vdf)>)> = vec![(String::new(), vec![])];
        let mut name: Option<String> = None;
        let mut it = text.chars().peekable();
        let close = |open: &mut Vec<(String, Vec<(String, Vdf)>)>| {
            if open.len() > 1
                && let Some((n, items)) = open.pop()
                && let Some(up) = open.last_mut()
            {
                up.1.push((n, Vdf::Block(items)));
            }
        };
        while let Some(c) = it.next() {
            let word = match c {
                '{' => {
                    // (Steam's go four deep: this is no file of its)
                    if open.len() > 32 {
                        break;
                    }
                    open.push((name.take().unwrap_or_default(), vec![]));
                    continue;
                }
                '}' => {
                    name = None;
                    close(&mut open);
                    continue;
                }
                '/' if it.peek() == Some(&'/') => {
                    it.by_ref().find(|c| *c == '\n');
                    continue;
                }
                // (a condition: "[$WIN32]")
                '[' => {
                    it.by_ref().find(|c| matches!(c, ']' | '\n'));
                    continue;
                }
                '"' => {
                    let mut s = String::new();
                    while let Some(c) = it.next() {
                        match c {
                            '"' => break,
                            '\\' => match it.next() {
                                Some('n') => s.push('\n'),
                                Some('t') => s.push('\t'),
                                Some(c) => s.push(c),
                                None => {}
                            },
                            c => s.push(c),
                        }
                    }
                    s
                }
                c if c.is_whitespace() || c.is_control() => continue,
                c => {
                    let mut s = String::from(c);
                    while let Some(c) = it.next_if(|c| !c.is_whitespace() && !matches!(c, '{' | '}' | '"')) {
                        s.push(c);
                    }
                    s
                }
            };
            match name.take() {
                None => name = Some(word),
                Some(n) => {
                    if let Some(b) = open.last_mut() {
                        b.1.push((n, Vdf::Text(word)));
                    }
                }
            }
        }
        while open.len() > 1 {
            close(&mut open);
        }
        Vdf::Block(open.pop().unwrap_or_default().1)
    }

    fn items(&self) -> impl Iterator<Item = (&str, &Vdf)> {
        match self {
            Vdf::Block(v) => v.as_slice(),
            Vdf::Text(_) => &[],
        }
        .iter()
        .map(|(k, v)| (k.as_str(), v))
    }

    fn get(&self, name: &str) -> Option<&Vdf> {
        self.items().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v)
    }

    fn text(&self) -> Option<&str> {
        match self {
            Vdf::Text(s) => Some(s),
            Vdf::Block(_) => None,
        }
    }
}

// ---- Epic Games ----

fn epic(out: &mut Games) {
    let dir = program_data().join(r"Epic\EpicGamesLauncher\Data\Manifests");
    out.extend(files_in(&dir).filter(|f| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("item"))).filter_map(|f| epic_game(&read_text(&f)?)));
}

fn epic_game(text: &str) -> Option<(PathBuf, String)> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let word = |k: &str| v[k].as_str().unwrap_or("").trim();
    // (the Unreal Engine and its plugins are installed the same way; what is added to a game is in the game's folder)
    let kinds: Vec<&str> = v["AppCategories"].as_array().map(|a| a.iter().filter_map(|k| k.as_str()).collect()).unwrap_or_default();
    let added = !word("MainGameAppName").is_empty() && word("MainGameAppName") != word("AppName");
    if added || (!kinds.is_empty() && !kinds.contains(&"games")) || word("InstallLocation").is_empty() {
        return None;
    }
    let folder = PathBuf::from(word("InstallLocation").replace('/', "\\"));
    let name = Some(word("DisplayName").to_string()).filter(|n| !n.is_empty()).or_else(|| folder_name(&folder))?;
    Some((folder, name))
}

// ---- those that write a key per game ----

/// A folder written by a store, and the name it gives, or else that of the folder.
fn found(folder: Option<String>, name: Option<String>) -> Option<(PathBuf, String)> {
    let folder = PathBuf::from(folder?.trim().trim_matches('"').replace('/', "\\"));
    let name = name.or_else(|| folder_name(&folder))?;
    Some((folder, name))
}

fn gog(out: &mut Games) {
    // (what is added to a game says which one it needs, and is in its folder)
    out.extend(machine(r"GOG.com\Games").iter().filter(|(_, k)| k.text("dependsOn").is_none()).filter_map(|(_, k)| found(k.text("path"), k.text("gameName"))));
}

fn ubisoft(out: &mut Games) {
    // (the number of the game is all the key says of it)
    out.extend(machine(r"Ubisoft\Launcher\Installs").iter().filter_map(|(_, k)| found(k.text("InstallDir"), None)));
}

/// EA writes the key where each game asks for it; these are the makers it is known of. The others are recognised by what
/// is beside the program (`beside`).
fn ea(out: &mut Games) {
    for maker in ["EA Games", "Respawn", "PopCap"] {
        for (name, k) in machine(maker) {
            let folder = k.text("Install Dir");
            let title = folder.as_deref().and_then(|f| ea_title(Path::new(f)));
            out.extend(found(folder, title.or(Some(name))));
        }
    }
}

fn rockstar(out: &mut Games) {
    let own = |n: &str| ["launcher", "rockstar games launcher", "rockstar games social club"].contains(&n.to_lowercase().as_str());
    out.extend(machine("Rockstar Games").into_iter().filter(|(n, _)| !own(n)).filter_map(|(n, k)| found(k.text("InstallFolder"), Some(n))));
}

fn battle_net(out: &mut Games) {
    for (_, k) in machine(r"Microsoft\Windows\CurrentVersion\Uninstall") {
        if k.text("UninstallString").is_some_and(|u| battle_net_game(&u)) {
            out.extend(found(k.text("InstallLocation"), k.text("DisplayName")));
        }
    }
}

/// Battle.net's own uninstaller is given the game's identity; the launcher itself has another command.
fn battle_net_game(uninstall: &str) -> bool {
    let u = uninstall.to_lowercase();
    u.find("battle.net").is_some_and(|i| u[i..].contains("--uid=")) && !u.contains("--uid=battle.net")
}

// ---- Riot Games ----

fn riot(out: &mut Games) {
    for d in files_in(&program_data().join(r"Riot Games\Metadata")) {
        for f in files_in(&d).filter(|f| f.to_string_lossy().ends_with(".product_settings.yaml")) {
            out.extend(read_text(&f).and_then(|t| riot_game(&t)));
        }
    }
}

fn riot_game(yaml: &str) -> Option<(PathBuf, String)> {
    let word = |k: &str| {
        // (only at the margin: the same word further in belongs to something else)
        let v = yaml.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix(':'))?.trim();
        let v = v.trim_matches(['"', '\'']).trim();
        (!v.is_empty()).then(|| v.to_string())
    };
    let name = word("shortcut_name").map(|n| n.trim_end_matches(".lnk").to_string());
    found(word("product_install_full_path"), name)
}

// ---- Xbox, Game Pass ----

fn xbox(out: &mut Games) {
    const FIXED: u32 = 3;
    let disks = unsafe { GetLogicalDrives() };
    for i in (0..26).filter(|i| disks >> i & 1 == 1) {
        let root = format!("{}:\\", (b'A' + i as u8) as char);
        // (a disk of the network or a card reader could take seconds to answer)
        if unsafe { GetDriveTypeW(&HSTRING::from(root.as_str())) } == FIXED {
            xbox_in(Path::new(&root), out);
        }
    }
}

fn xbox_in(disk: &Path, out: &mut Games) {
    let named = std::fs::read(disk.join(".GamingRoot")).ok().map(|b| gaming_root(&b)).unwrap_or_default();
    let mut folders = vec![disk.join("XboxGames"), disk.join(r"Program Files\ModifiableWindowsApps")];
    folders.extend(named.into_iter().filter(|n| !n.eq_ignore_ascii_case("XboxGames")).map(|n| disk.join(n)));
    for game in folders.iter().flat_map(|f| files_in(f)) {
        let config = read_text(&game.join(r"Content\MicrosoftGame.config")).or_else(|| read_text(&game.join("MicrosoftGame.config")));
        let Some(name) = config.and_then(|c| xbox_name(&c).or_else(|| folder_name(&game))) else { continue };
        out.push((game, name));
    }
}

/// The folders written in `.GamingRoot`: "RGBX", how many, then each one in UTF-16 with a zero after it.
fn gaming_root(b: &[u8]) -> Vec<String> {
    let Some(rest) = b.strip_prefix(b"RGBX").filter(|r| r.len() >= 4) else { return vec![] };
    let count = u32::from_le_bytes([rest[0], rest[1], rest[2], rest[3]]).min(64) as usize;
    let wide: Vec<u16> = rest[4..].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    wide.split(|c| *c == 0)
        .take(count)
        .map(|s| String::from_utf16_lossy(s).trim_matches('\\').to_string())
        .filter(|s| !s.is_empty() && !s.contains("..") && !s.contains(':'))
        .collect()
}

/// The name in a `MicrosoftGame.config`, unless it is only a reference to a table of texts.
fn xbox_name(xml: &str) -> Option<String> {
    let xml = without_comments(xml);
    let at = xml.find("<ShellVisuals")?;
    let tag = &xml[at..at + xml[at..].find('>')?];
    let v = tag.split_once("DefaultDisplayName")?.1.trim_start().strip_prefix('=')?.trim_start();
    let q = v.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let name = unescaped(v[1..].split(q).next()?);
    (!name.is_empty() && !name.starts_with("ms-resource")).then_some(name)
}

// ---- what is beside a program ----

/// The name of the game a program belongs to, from the files every game of some stores carries (EA, Xbox), in its folder or
/// one of those above. For a game a store installed where nothing else tells.
pub fn beside(program: &Path) -> Option<String> {
    let wide = too_wide();
    program.ancestors().skip(1).take(7).take_while(|d| narrow(d, &wide)).find_map(|d| {
        let name = match read_text(&d.join("MicrosoftGame.config")) {
            Some(c) => xbox_name(&c),
            None if d.join(r"__Installer\installerdata.xml").is_file() => ea_title(d),
            None => return None,
        };
        name.or_else(|| folder_name(d))
    })
}

fn ea_title(folder: &Path) -> Option<String> {
    ea_name(&read_text(&folder.join(r"__Installer\installerdata.xml"))?)
}

/// The title written for the person in EA's file, in English when there are several.
fn ea_name(xml: &str) -> Option<String> {
    let xml = without_comments(xml);
    let mut first = None;
    for part in xml.split("<gameTitle ").skip(1) {
        let Some((tag, rest)) = part.split_once('>') else { break };
        let name = unescaped(rest.split('<').next().unwrap_or(""));
        if name.is_empty() {
            continue;
        }
        if tag.contains("en_US") {
            return Some(name);
        }
        first.get_or_insert(name);
    }
    first
}

fn without_comments(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(a) = rest.find("<!--") {
        out.push_str(&rest[..a]);
        rest = rest[a..].find("-->").map_or("", |b| &rest[a + b + 3..]);
    }
    out + rest
}

fn unescaped(s: &str) -> String {
    let mut s = s.trim().to_string();
    for (a, b) in [("&quot;", "\""), ("&apos;", "'"), ("&#39;", "'"), ("&lt;", "<"), ("&gt;", ">"), ("&#174;", ""), ("&#8482;", ""), ("&amp;", "&")] {
        if s.contains(a) {
            s = s.replace(a, b);
        }
    }
    s
}

// ---- Windows ----

/// What Windows keeps for its own recorder: the programs it took for games.
fn marked() -> Vec<(PathBuf, bool)> {
    let Some(k) = Key::open(HKEY_CURRENT_USER, r"System\GameConfigStore\Children") else { return vec![] };
    k.each().iter().filter_map(|(_, k)| Some((PathBuf::from(k.text("MatchedExeFullPath")?), k.text("TitleId").is_some()))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("plume-replay-test-stores-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn steam_with_two_libraries() {
        let d = folder("steam");
        let (main, second) = (d.join("Steam"), d.join("Second"));
        for l in [&main, &second] {
            std::fs::create_dir_all(l.join("steamapps")).unwrap();
        }
        let esc = |p: &Path| p.display().to_string().replace('\\', "\\\\");
        let list = format!(
            "\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t\t\"apps\"\n\t\t{{\n\t\t\t\"10\"\t\t\"5\"\n\t\t}}\n\t}}\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n",
            esc(&main),
            esc(&second)
        );
        std::fs::write(main.join(r"steamapps\libraryfolders.vdf"), list).unwrap();
        let game = |l: &Path, id: u32, name: &str, dir: &str| {
            std::fs::write(
                l.join(format!(r"steamapps\appmanifest_{id}.acf")),
                format!("\"AppState\"\n{{\n\t\"appid\"\t\"{id}\"\n\t\"name\"\t\t\"{name}\"\n\t\"installdir\"\t\t\"{dir}\"\n}}"),
            )
            .unwrap();
        };
        game(&main, 10, "Northern \\\"Lights\\\" 2", "NorthernLights");
        game(&main, 11, "Steamworks Common Redistributables", "Steamworks Shared");
        game(&second, 12, "Proton 9.0", "Proton 9.0");
        game(&second, 13, "Protonaut", "Protonaut");
        game(&second, 16, "Proton Experimental", "Proton - Experimental");
        game(&second, 14, "Elsewhere", "..\\\\..");
        std::fs::write(second.join(r"steamapps\appmanifest_15.acf"), "\u{0}\u{0}\u{0}garbage{{{").unwrap();
        let mut g = vec![];
        steam_in(&main, &mut g);
        g.sort();
        let want = [
            (second.join(r"steamapps\common\Protonaut"), "Protonaut".to_string()),
            (main.join(r"steamapps\common\NorthernLights"), "Northern \"Lights\" 2".to_string()),
        ];
        assert_eq!(g, want);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn steam_files_old_or_cut_short() {
        // the older form of the list, with a line that is no folder
        let old = steam_libraries("\"LibraryFolders\" { \"TimeNextStatsReport\" \"9\" \"1\" \"D:\\\\Games\\\\Steam\" // here\n \"2\" \"E:\\\\S\" }");
        assert_eq!(old, [PathBuf::from(r"D:\Games\Steam"), PathBuf::from(r"E:\S")]);
        // a file that stops in the middle still tells what it had
        assert_eq!(steam_game("\"AppState\" { \"name\" \"Half\" \"installdir\" \"Half Game\" \"Sta"), Some(("Half Game".into(), "Half".into())));
        assert_eq!(steam_game("\"AppState\" { \"installdir\" \"No Name\" }"), Some(("No Name".into(), "No Name".into())));
        for bad in ["", "}}}}", "\"", "\"AppState\"", "\"AppState\" { \"name\" \"x\" }", "\"AppState\" \"installdir\"", "{{{{{{"] {
            assert_eq!(steam_game(bad), None, "{bad}");
        }
        // thousands of blocks one inside the other do not exhaust the thread's stack
        assert_eq!(steam_game(&"{".repeat(200_000)), None);
    }

    #[test]
    fn epic_games_only() {
        let game = r#"{"DisplayName":"Hill Climb","InstallLocation":"D:/Epic/HillClimb","AppName":"abc","MainGameAppName":"abc","AppCategories":["public","games","applications"]}"#;
        assert_eq!(epic_game(game), Some((PathBuf::from(r"D:\Epic\HillClimb"), "Hill Climb".into())));
        assert_eq!(epic_game(&game.replace("\"games\"", "\"engines\"")), None, "an engine is no game");
        assert_eq!(epic_game(&game.replace("\"MainGameAppName\":\"abc\"", "\"MainGameAppName\":\"def\"")), None, "nor is what is added to one");
        assert_eq!(epic_game(r#"{"InstallLocation":"D:\\Epic\\Nameless"}"#), Some((PathBuf::from(r"D:\Epic\Nameless"), "Nameless".into())));
        assert_eq!(epic_game("{\"DisplayName\": \"Cut"), None);
    }

    #[test]
    fn riot_and_battle_net() {
        let y = "auto: false\nlocale_data:\n    shortcut_name: \"wrong\"\nproduct_install_full_path: \"C:/Riot Games/VALORANT/live\"\nshortcut_name: \"VALORANT.lnk\"\n";
        assert_eq!(riot_game(y), Some((PathBuf::from(r"C:\Riot Games\VALORANT\live"), "VALORANT".into())));
        assert_eq!(riot_game("product_install_full_path: \"D:/R/Rift/live\"").unwrap().1, "Rift", "a folder that says nothing is passed over");
        assert_eq!(riot_game("settings:\n"), None);
        assert!(battle_net_game(r#""C:\ProgramData\Battle.net\Agent\Blizzard Uninstaller.exe" --lang=enUS --uid=fenris --displayname="Diablo IV""#));
        assert!(!battle_net_game(r#""C:\Program Files\Other\Uninstaller.exe" --uid=x"#));
    }

    #[test]
    fn xbox_games_of_a_disk() {
        let d = folder("xbox");
        let mut root = b"RGBX\x02\0\0\0".to_vec();
        for n in ["XboxGames", "My Games"] {
            root.extend(n.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        }
        std::fs::write(d.join(".GamingRoot"), &root).unwrap();
        let game = |dir: &str, config: &str| {
            std::fs::create_dir_all(d.join(dir).join("Content")).unwrap();
            std::fs::write(d.join(dir).join(r"Content\MicrosoftGame.config"), config).unwrap();
        };
        game(r"XboxGames\Sea", r#"<Game><!-- <ShellVisuals DefaultDisplayName="No"/> --><ShellVisuals Logo="a" DefaultDisplayName="Sea &amp; Sky" /></Game>"#);
        game(r"My Games\Moon", r#"<Game><ShellVisuals DefaultDisplayName="ms-resource:Name"/></Game>"#);
        std::fs::create_dir_all(d.join(r"XboxGames\GameSave")).unwrap();
        let mut g = vec![];
        xbox_in(&d, &mut g);
        g.sort();
        assert_eq!(g, [(d.join(r"My Games\Moon"), "Moon".to_string()), (d.join(r"XboxGames\Sea"), "Sea & Sky".to_string())]);
        for cut in 0..root.len() {
            gaming_root(&root[..cut]);
        }
        assert!(gaming_root(b"RGBX\xff\xff\xff\xffA\0:\0").is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn what_is_beside_a_program() {
        let d = folder("beside");
        let bin = d.join(r"Racer\Binaries\Win64");
        std::fs::create_dir_all(&bin).unwrap();
        let exe = bin.join("racer.exe");
        assert_eq!(beside(&exe), None);
        std::fs::create_dir_all(d.join(r"Racer\__Installer")).unwrap();
        let xml = r#"<DiPManifest><gameTitles><gameTitle locale="fr_FR">Le Coureur</gameTitle><gameTitle locale="en_US">The Racer™</gameTitle></gameTitles></DiPManifest>"#;
        std::fs::write(d.join(r"Racer\__Installer\installerdata.xml"), xml).unwrap();
        assert_eq!(beside(&exe).as_deref(), Some("The Racer™"));
        std::fs::write(d.join(r"Racer\__Installer\installerdata.xml"), "damaged <gameTitle").unwrap();
        assert_eq!(beside(&exe).as_deref(), Some("Racer"), "the folder's name when the file does not tell");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_program_finds_its_game() {
        let s = Stores {
            games: vec![
                (r"D:\Games\Far".into(), "Far".into()),
                (r"d:/games/far/Mods/Farther".into(), "Farther".into()),
                (r"D:\Games\Farm".into(), "Farm".into()),
            ],
            marked: vec![(r"C:\A\b.exe".into(), false), (r"C:\A\B.exe".into(), true)],
        };
        assert_eq!(s.name_of(Path::new(r"d:\GAMES\far\bin\far.exe")), Some("Far"));
        assert_eq!(s.name_of(Path::new(r"D:\Games\Far\Mods\Farther\x.exe")), Some("Farther"));
        assert_eq!(s.name_of(Path::new(r"D:\Games\Farm\far.exe")), Some("Farm"));
        assert_eq!(s.name_of(Path::new(r"D:\Games\other.exe")), None);
        assert_eq!((s.marked(Path::new(r"c:\a\B.EXE")), s.marked(Path::new(r"c:\a\c.exe"))), (Some(true), None));
    }

    /// A damaged entry must not turn the whole PC into a game.
    #[test]
    fn a_folder_that_holds_everything_is_no_game() {
        let wide = too_wide();
        let windows = std::env::var("WINDIR").unwrap();
        for bad in ["", "C:", r"C:\", r"D:\", "games", r"C:\Users", r"C:\Program Files", r"c:/program files/", r"D:\Games\..\..", windows.as_str()] {
            assert!(!narrow(Path::new(bad), &wide), "{bad}");
        }
        for good in [r"D:\GTAV", r"C:\Program Files\Epic Games\GTAV"] {
            assert!(narrow(Path::new(good), &wide), "{good}");
        }
    }

    #[test]
    fn folders_that_say_nothing_are_passed_over() {
        let n = |p: &str| folder_name(Path::new(p));
        assert_eq!(n(r"D:\Games\Moon Base\Moon\Binaries\Win64").as_deref(), Some("Moon"));
        assert_eq!(n(r"C:\Apps\Thing\app-1.0.92").as_deref(), Some("Thing"));
        assert_eq!(n(r"C:\Program Files\bin"), None);
        assert_eq!(n(r"C:\"), None);
    }

    /// The real PC, counts only: `cargo test -- --ignored --nocapture real_pc_stores`.
    #[test]
    #[ignore]
    fn real_pc_stores() {
        for (name, read) in [
            ("steam", steam as fn(&mut Games)),
            ("epic", epic),
            ("gog", gog),
            ("ubisoft", ubisoft),
            ("ea", ea),
            ("rockstar", rockstar),
            ("battle.net", battle_net),
            ("riot", riot),
            ("xbox", xbox),
        ] {
            let mut g = vec![];
            let t = std::time::Instant::now();
            read(&mut g);
            println!("{name}: {} games, {} folders there, {:.1} ms", g.len(), g.iter().filter(|g| g.0.is_dir()).count(), t.elapsed().as_secs_f64() * 1000.0);
        }
        for i in 0..3 {
            let t = std::time::Instant::now();
            let s = Stores::read();
            println!(
                "all, time {i}: {} games, {} marked by Windows ({} on its list), {:.1} ms",
                s.games.len(),
                s.marked.len(),
                s.marked.iter().filter(|m| m.1).count(),
                t.elapsed().as_secs_f64() * 1000.0
            );
        }
    }
}
