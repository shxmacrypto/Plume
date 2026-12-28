//! The installed apps: the shortcuts of the Start menu (for everyone and for this user), then the apps Windows
//! lists in its Apps folder (Store apps, and the rest). Read on a worker thread (COM initialized there).

use crate::rank::{Item, Kind, fold};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        Storage::FileSystem::GetDriveTypeW,
        System::Com::CoTaskMemFree,
        UI::Shell::{
            BHID_EnumItems, FOLDERID_CommonPrograms, FOLDERID_Programs, IEnumShellItems, IShellItem, KF_FLAG_DEFAULT, SHCreateItemFromParsingName,
            SHGetKnownFolderPath, SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
        },
    },
    core::{GUID, HSTRING, PWSTR},
};

/// What `GetDriveTypeW` says of a disk of the PC.
const DRIVE_FIXED: u32 = 3;

#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub name: String,
    /// Folded name, for matching.
    pub folded: String,
    /// The name of its shortcut's file, folded, when it is another one ("Registry Editor", shown "Éditeur du Registre").
    pub also: String,
    /// What opens it: the shortcut's path, or "shell:AppsFolder\<id>".
    pub target: String,
    /// The shortcut itself (Ctrl+Enter shows it in its folder).
    pub path: Option<PathBuf>,
    /// The same app in Windows' Apps folder, when both are there: picked once under that name, it is known under this one.
    pub twin: Option<String>,
}

pub fn known_folder(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}

/// Shortcuts that are not apps to open.
fn unwanted(name: &str) -> bool {
    let n = fold(name);
    ["uninstall", "desinstall", "readme", "read me", "release notes", "license", "licence", "website", "site web", "help and support", "documentation"]
        .iter()
        .any(|w| n.contains(w))
}

fn walk(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let Ok(t) = e.file_type() else { continue };
        if t.is_dir() {
            if depth < 6 {
                walk(&p, depth + 1, out);
            }
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
            out.push(p);
        }
    }
}

/// The Start menu folders (tests: PLUME_LAUNCHER_APPS_DIR, one folder, and no Apps folder).
fn start_menus() -> Vec<PathBuf> {
    if let Some(d) = std::env::var_os("PLUME_LAUNCHER_APPS_DIR") {
        return vec![PathBuf::from(d)];
    }
    [known_folder(&FOLDERID_Programs), known_folder(&FOLDERID_CommonPrograms)].into_iter().flatten().collect()
}

fn display(item: &IShellItem, how: SIGDN) -> Option<String> {
    unsafe {
        let p: PWSTR = item.GetDisplayName(how).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

/// The apps of the Apps folder: (name, parsing name).
fn apps_folder() -> Vec<(String, String)> {
    let mut out = vec![];
    unsafe {
        let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from("shell:AppsFolder"), None) else { return out };
        let Ok(list) = folder.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else { return out };
        loop {
            let mut one = [None];
            let mut got = 0u32;
            if list.Next(&mut one, Some(&mut got)).is_err() || got == 0 {
                break;
            }
            let Some(item) = one[0].take() else { break };
            if let (Some(name), Some(id)) = (display(&item, SIGDN_NORMALDISPLAY), display(&item, SIGDN_PARENTRELATIVEPARSING)) {
                out.push((name, id));
            }
        }
    }
    out
}

/// The name Windows shows for a shortcut, in its language: the file "Registry Editor.lnk" is "Éditeur du Registre" in
/// the Start menu of a French Windows, and in the Apps folder.
fn shown_name(link: &Path) -> Option<String> {
    let item = unsafe { SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(link.as_os_str()), None) }.ok()?;
    let name = display(&item, SIGDN_NORMALDISPLAY)?;
    let name = if name.to_lowercase().ends_with(".lnk") { name[..name.len() - 4].to_string() } else { name };
    (!name.trim().is_empty()).then_some(name)
}

/// Every app, each name once. To call on a thread where COM is initialized.
pub fn load() -> Vec<App> {
    let mut links = vec![];
    for dir in start_menus() {
        walk(&dir, 0, &mut links);
    }
    let links = links
        .into_iter()
        .filter_map(|p| {
            let file = p.file_stem()?.to_string_lossy().to_string();
            Some((shown_name(&p).unwrap_or_else(|| file.clone()), file, p))
        })
        .collect();
    let store = if std::env::var_os("PLUME_LAUNCHER_APPS_DIR").is_none() { apps_folder() } else { vec![] };
    merge(links, store)
}

/// The shortcuts of the Start menu (name shown, name of the file, file) and the apps of the Apps folder (name, id)
/// in one list, each app once.
fn merge(links: Vec<(String, String, PathBuf)>, store: Vec<(String, String)>) -> Vec<App> {
    let mut apps: Vec<App> = vec![];
    // by name, shown or of the file: its place in the list
    let mut seen: HashMap<String, usize> = HashMap::new();
    // this user's shortcuts first: they win over the shared ones of the same name
    for (name, file, p) in links {
        let (folded, also) = (fold(&name), fold(&file));
        if unwanted(&name) || unwanted(&file) || seen.contains_key(&folded) {
            continue;
        }
        seen.insert(folded.clone(), apps.len());
        let also = if also == folded { String::new() } else { also };
        apps.push(App { name, folded, also, target: p.display().to_string(), path: Some(p), twin: None });
    }
    for (name, id) in store {
        let low = id.to_lowercase();
        // documents and web links listed there are not apps
        if [".txt", ".chm", ".url", ".htm", ".html", ".pdf", ".rtf"].iter().any(|x| low.ends_with(x)) || low.starts_with("http") {
            continue;
        }
        let (folded, target) = (fold(&name), format!("shell:AppsFolder\\{id}"));
        if unwanted(&name) {
            continue;
        }
        if let Some(&i) = seen.get(&folded) {
            apps[i].twin.get_or_insert(target);
            continue;
        }
        seen.insert(folded.clone(), apps.len());
        apps.push(App { name, folded, also: String::new(), target, path: None, twin: None });
    }
    apps.sort_by(|a, b| a.folded.cmp(&b.folded));
    apps
}

/// Where something picked before is now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whereabouts {
    /// It is there, or nothing says that it is not.
    Here,
    /// Its disk is there, and it is not on it any more.
    Gone,
    /// Its disk is not there: a USB key that is not plugged in, a network drive that is not connected.
    Away,
}

/// Looks for a file, a folder or a shortcut on a drive ("D:\Photos"); anything else (a settings page, an app of Windows'
/// Apps folder) is `Here`.
pub fn whereabouts(target: &str) -> Whereabouts {
    let missing = |p: &str| std::fs::symlink_metadata(p).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
    match target.get(..3) {
        Some(root) if root.ends_with(":\\") && missing(target) => {
            if std::fs::metadata(root).is_ok() {
                Whereabouts::Gone
            } else {
                Whereabouts::Away
            }
        }
        _ => Whereabouts::Here,
    }
}

/// Of the results picked before (kind, target), those which exist no more. An app of Windows' Apps folder is gone when
/// the list `apps`, just read, has some of them and not that one; a file or a shortcut when its disk is there and it is
/// not (a disk of the PC: a USB key not plugged in or a server away say nothing).
pub fn gone(picks: Vec<Item>, apps: &[App]) -> Vec<Item> {
    let ids: HashSet<String> =
        apps.iter().flat_map(|a| [Some(&a.target), a.twin.as_ref()]).flatten().filter(|t| t.starts_with("shell:")).map(|t| t.to_lowercase()).collect();
    let fixed = |t: &str| t.get(..3).is_some_and(|root| root.ends_with(":\\") && unsafe { GetDriveTypeW(&HSTRING::from(root)) } == DRIVE_FIXED);
    picks
        .into_iter()
        .filter(|i| match i.kind {
            Kind::App if i.target.starts_with("shell:") => !ids.is_empty() && !ids.contains(&i.target.to_lowercase()),
            Kind::App | Kind::File | Kind::Folder => {
                fixed(&i.target) && std::fs::symlink_metadata(&i.target).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
            }
            _ => false,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn not_apps() {
        assert!(unwanted("Uninstall Foo"));
        assert!(unwanted("Désinstaller Bar"));
        assert!(unwanted("Foo Website"));
        assert!(!unwanted("Visual Studio Code"));
    }

    /// A Windows which is not in English names its tools in its language in the Start menu and the Apps folder; their
    /// shortcuts' files keep an English name.
    #[test]
    fn each_app_once_whatever_the_language_of_windows() {
        let link = |shown: &str, file: &str| (shown.to_string(), file.to_string(), PathBuf::from(format!(r"C:\menu\{file}.lnk")));
        let links = vec![link("Éditeur du Registre", "Registry Editor"), link("Paint.NET", "Paint.NET"), link("Désinstaller X", "Uninstall X")];
        let id = |name: &str, id: &str| (name.to_string(), id.to_string());
        let store = vec![id("Éditeur du Registre", "Microsoft.AutoGenerated.{1}"), id("Calculatrice", "Calc!App"), id("Lisez-moi", "C:\\x\\a.txt")];
        let apps = merge(links, store);
        let names: Vec<&str> = apps.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["Calculatrice", "Éditeur du Registre", "Paint.NET"]);
        // found by both names, and opened by its shortcut
        assert_eq!((apps[1].also.as_str(), apps[1].target.as_str()), ("registry editor", r"C:\menu\Registry Editor.lnk"));
        assert_eq!(apps[1].twin.as_deref(), Some("shell:AppsFolder\\Microsoft.AutoGenerated.{1}"));
        assert!(apps[2].also.is_empty());
    }

    #[test]
    fn what_is_gone() {
        let dir = std::env::temp_dir().join(format!("plume-launcher-gone-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let here = dir.join("here.txt");
        std::fs::write(&here, b"x").unwrap();
        let item = |kind, target: String| Item { kind, title: "x".into(), sub: String::new(), target, icon: String::new() };
        let picks = vec![
            item(Kind::File, here.display().to_string()),
            item(Kind::File, dir.join("gone.txt").display().to_string()),
            item(Kind::App, dir.join("gone.lnk").display().to_string()),
            item(Kind::App, "shell:AppsFolder\\Kept!App".into()),
            item(Kind::App, "shell:AppsFolder\\Removed!App".into()),
            item(Kind::Setting, "ms-settings:display".into()),
            // a server that does not answer says nothing
            item(Kind::File, r"\\nowhere\share\a.txt".into()),
        ];
        let apps = merge(vec![], vec![("Kept".into(), "Kept!App".into())]);
        let out: Vec<String> = gone(picks.clone(), &apps).into_iter().map(|i| i.target).collect();
        assert_eq!(out, [picks[1].target.clone(), picks[2].target.clone(), picks[4].target.clone()]);
        // the Apps folder could not be read: its apps are not taken for removed
        assert_eq!(gone(picks, &[]).len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A folder of a USB key that is not plugged in is not a folder that was deleted.
    #[test]
    fn a_disk_that_is_not_there_is_not_a_file_that_is_gone() {
        let here = std::env::temp_dir().display().to_string();
        assert_eq!(whereabouts(&here), Whereabouts::Here);
        assert_eq!(whereabouts(&format!("{here}\\plume-launcher-never-there\\a.txt")), Whereabouts::Gone);
        let free = (b'A'..=b'Z').rev().map(|c| format!("{}:\\", c as char)).find(|r| std::fs::metadata(r).is_err()).expect("a letter without a disk");
        assert_eq!(whereabouts(&format!("{free}Photos")), Whereabouts::Away);
        assert_eq!(whereabouts(&free), Whereabouts::Away);
        for t in ["ms-settings:display", r"shell:AppsFolder\x!App", r"\\nowhere\share\a.txt", "é", ""] {
            assert_eq!(whereabouts(t), Whereabouts::Here, "{t}");
        }
    }

    #[test]
    fn reads_a_start_menu_folder() {
        let dir = std::env::temp_dir().join(format!("plume-launcher-apps-{}", std::process::id()));
        let sub = dir.join("Tools");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(dir.join("Alpha.lnk"), b"x").unwrap();
        std::fs::write(sub.join("Beta.lnk"), b"x").unwrap();
        std::fs::write(sub.join("Uninstall Beta.lnk"), b"x").unwrap();
        std::fs::write(sub.join("notes.txt"), b"x").unwrap();
        let mut found = vec![];
        walk(&dir, 0, &mut found);
        let mut names: Vec<String> = found.iter().filter_map(|p| p.file_stem()).map(|s| s.to_string_lossy().to_string()).filter(|n| !unwanted(n)).collect();
        names.sort();
        assert_eq!(names, ["Alpha", "Beta"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
