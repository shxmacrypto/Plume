//! What can be done with a result: the list opened by Tab, the right arrow or a right click. The first one is what
//! Enter does.

use crate::{
    commands::Command,
    i18n::{fill, tr},
    rank::{Item, Kind},
    settings::ENGINES,
    ui::{self, GLOBE},
};
use plume_ui::icons::{self, Icon, Part};

const SHIELD: Icon = Icon { name: "LAUNCHER_SHIELD", vb: 16.0, parts: &[Part::P("M8 2 3 4v4c0 3 2.2 5.2 5 6 2.8-.8 5-3 5-6V4z")] };
const OPEN: Icon = Icon { name: "LAUNCHER_OPEN", vb: 16.0, parts: &[Part::P("M6.5 3.5h-3v9h9v-3"), Part::P("M9 3h4v4"), Part::P("M12.7 3.3 7.5 8.5")] };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Open,
    /// Its folder, with it selected.
    Folder,
    Admin,
    /// Windows' "Open with".
    With,
    CopyPath,
    /// The calculation and its answer.
    CopyLine,
    /// The same words in another search engine (its place in `ENGINES`).
    Engine(usize),
    /// Always first in the empty box, or no longer.
    Pin,
    Unpin,
    /// A short name of the person's own to find it by, or no longer.
    Name,
    Unname,
    /// No longer among the recent picks.
    Forget,
    /// Asks a window to close.
    CloseWindow,
    /// A command that closes everything: yes, or no.
    Confirm,
    Cancel,
}

/// A line of the list.
pub struct Entry {
    pub act: Act,
    pub label: String,
    pub keys: &'static str,
    pub icon: &'static Icon,
}

/// Can it be started as administrator? A program or the shortcut of one.
fn runs(item: &Item) -> bool {
    let t = item.target.to_lowercase();
    let ends = |list: &[&str]| list.iter().any(|x| t.ends_with(x));
    match item.kind {
        Kind::App => ends(&[".lnk", ".exe"]),
        Kind::File => ends(&[".exe", ".bat", ".cmd", ".msi", ".lnk"]),
        _ => false,
    }
}

/// The actions of a result. `kept`: it is among the picks remembered; `pinned`: at the top of the empty box; `named`: it has
/// a short name; `engine`: the search engine chosen.
pub fn of(item: &Item, kept: bool, pinned: bool, named: bool, engine: &str) -> Vec<Entry> {
    let mut out = vec![];
    let mut add = |act, label: String, keys, icon| out.push(Entry { act, label, keys, icon });
    match item.kind {
        Kind::Calc => {
            add(Act::Open, tr("Copy").into(), "\u{21b5}", &icons::COPY);
            add(Act::CopyLine, tr("Copy the whole calculation").into(), "", &ui::CALC);
        }
        Kind::Web => {
            let search = crate::typed::is_search(item);
            add(Act::Open, if search { tr("Search") } else { tr("Open") }.into(), "\u{21b5}", &GLOBE);
            for (i, e) in ENGINES.iter().enumerate().filter(|(_, e)| search && e.0 != engine) {
                add(Act::Engine(i), fill(tr("Search with {name}"), &[e.1]), "", &icons::SEARCH);
            }
        }
        Kind::Window => {
            add(Act::Open, tr("Switch to it").into(), "\u{21b5}", &OPEN);
            add(Act::CloseWindow, tr("Close the window").into(), "", &icons::CLOSE);
        }
        Kind::Command => add(Act::Open, tr("Run").into(), "\u{21b5}", Command::of(&item.target).map_or(&OPEN, |c| c.icon())),
        _ => {
            add(Act::Open, tr("Open").into(), "\u{21b5}", &OPEN);
            if ui::can_reveal(item) {
                add(Act::Folder, tr("Open its folder").into(), "Ctrl+\u{21b5}", &icons::FOLDER);
            }
            if runs(item) {
                add(Act::Admin, tr("Run as administrator").into(), "Ctrl+Shift+\u{21b5}", &SHIELD);
            }
            if item.kind == Kind::File && !runs(item) {
                add(Act::With, tr("Open with…").into(), "", &ui::APPS);
            }
            if ui::can_reveal(item) {
                add(Act::CopyPath, tr("Copy its path").into(), "Ctrl+Shift+C", &icons::COPY);
            }
            if pinned {
                add(Act::Unpin, tr("Unpin").into(), "", &icons::PIN);
            } else {
                add(Act::Pin, tr("Pin to the top").into(), "", &icons::PIN);
            }
            if named {
                add(Act::Unname, tr("Remove its short name").into(), "", &icons::PENCIL);
            } else {
                add(Act::Name, tr("Give it a short name").into(), "", &icons::PENCIL);
            }
            if kept && !pinned {
                add(Act::Forget, tr("Remove from recent items").into(), "", &icons::CLOSE);
            }
        }
    }
    out
}

/// The question before a command that closes everything; the second line, where the keyboard is, does nothing: Enter
/// pressed twice by habit does not restart the PC.
pub fn confirm(c: Command) -> Option<Vec<Entry>> {
    let yes = Entry { act: Act::Confirm, label: c.confirm()?.into(), keys: "", icon: c.icon() };
    Some(vec![yes, Entry { act: Act::Cancel, label: tr("Cancel").into(), keys: "Esc", icon: &icons::CLOSE }])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acts(kind: Kind, target: &str, kept: bool) -> Vec<Act> {
        let it = Item { kind, title: "x".into(), sub: String::new(), target: target.into(), icon: String::new() };
        of(&it, kept, false, false, "google").into_iter().map(|e| e.act).collect()
    }

    /// Only what does something is offered: a Store app has no folder to show nor file to run as administrator.
    #[test]
    fn what_each_result_offers() {
        use Act::*;
        assert_eq!(acts(Kind::App, r"C:\menu\Paint.lnk", false), [Open, Folder, Admin, CopyPath, Pin, Name]);
        assert_eq!(acts(Kind::App, r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", false), [Open, Pin, Name]);
        assert_eq!(acts(Kind::File, r"C:\a\notes.txt", true), [Open, Folder, With, CopyPath, Pin, Name, Forget]);
        assert_eq!(acts(Kind::File, r"C:\a\setup.EXE", false), [Open, Folder, Admin, CopyPath, Pin, Name]);
        assert_eq!(acts(Kind::Folder, r"C:\a", false), [Open, Folder, CopyPath, Pin, Name]);
        assert_eq!(acts(Kind::Setting, "ms-settings:display", true), [Open, Pin, Name, Forget]);
        assert_eq!(acts(Kind::Calc, "4", false), [Open, CopyLine]);
        assert_eq!(acts(Kind::Window, "12", false), [Open, CloseWindow]);
        assert_eq!(acts(Kind::Command, "lock", false), [Open]);
        assert_eq!(confirm(Command::Restart).map(|l| l[1].act), Some(Cancel));
        assert!(confirm(Command::Lock).is_none());
        // the other search engines for a search, none for an address typed
        assert_eq!(acts(Kind::Web, "https://www.google.com/search?q=x", false), [Open, Engine(1), Engine(2), Engine(3)]);
        assert_eq!(acts(Kind::Web, "https://example.com", false), [Open]);
    }
}
