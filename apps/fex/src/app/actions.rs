//! Ce que l'on fait aux fichiers et à la fenêtre : menus contextuels, renommer, supprimer, couper, copier,
//! coller, nouveau dossier, propriétés, réglages. Les opérations elles-mêmes sont confiées au shell de Windows.

use super::{
    App, EditKind, Id, LIST_TOP, ROW_H, i18n,
    model::{Location, Restore, leaf},
    search, search_order,
};
use super::{
    sheet::SheetKind,
    undo::{self, Undo},
};
use crate::{
    shell::{
        self,
        archive::{self, Failure, Format},
        backups,
        integration::Classes,
        menu::{self, Menu, Picked},
        ops,
        work::{Left, Work},
    },
    ui::{Cx, Mods, Pt, Rect, Window, rect},
};
use fex_core::{
    SortKey,
    query::{KINDS, Kind, Options},
};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool, mpsc},
};

/// Numéros de nos entrées de menu (au-dessus de ceux réservés au shell).
pub(super) mod cmd {
    pub const OPEN: u32 = 0x7001;
    pub const OPEN_TAB: u32 = 0x7002;
    pub const COPY_PATH: u32 = 0x7003;
    pub const PIN: u32 = 0x7004;
    pub const UNPIN: u32 = 0x7005;
    pub const REFRESH: u32 = 0x7006;
    pub const PASTE: u32 = 0x7007;
    pub const NEW_FOLDER: u32 = 0x7008;
    pub const SORT_NAME: u32 = 0x7009;
    pub const SORT_DATE: u32 = 0x700A;
    pub const SORT_TYPE: u32 = 0x700B;
    pub const SORT_SIZE: u32 = 0x700C;
    pub const ASC: u32 = 0x700D;
    pub const DESC: u32 = 0x700E;
    pub const HIDDEN: u32 = 0x700F;
    pub const PREVIEW: u32 = 0x7050;
    pub const UNDO: u32 = 0x7051;
    pub const RENAME: u32 = 0x7053;
    pub const ADD_TO_CATEGORY: u32 = 0x7054;
    pub const SHOW_RECENT: u32 = 0x7055;
    pub const SORT_CREATED: u32 = 0x7056;
    pub const SORT_FOLDER: u32 = 0x7057;
    pub const CLEAR_FILTERS: u32 = 0x7058;
    /// « Supprimer » d'une sélection de plusieurs dossiers (résultats de recherche), que Windows ne met pas au menu.
    pub const DELETE: u32 = 0x7059;
    /// Filtres de date de modification puis de taille, dans l'ordre de `DATE_FILTERS` et `SIZE_FILTERS`.
    pub const DATE_FILTER: u32 = 0x7070;
    pub const SIZE_FILTER: u32 = 0x7080;
    /// Taille des icônes : très grandes, grandes, moyennes, petites ; puis les détails.
    pub const VIEW_SIZE: u32 = 0x7060;
    pub const VIEW_DETAILS: u32 = 0x7064;
    pub const EXT: u32 = 0x7010;
    pub const TERMINAL: u32 = 0x7011;
    pub const PROPERTIES: u32 = 0x7012;
    pub const NEW_TAB: u32 = 0x7013;
    pub const DUP_TAB: u32 = 0x7014;
    pub const CLOSE_TAB: u32 = 0x7015;
    pub const CLOSE_OTHERS: u32 = 0x7016;
    pub const THEME_SYSTEM: u32 = 0x7017;
    pub const THEME_DARK: u32 = 0x7018;
    pub const THEME_LIGHT: u32 = 0x7019;
    pub const LANG_AUTO: u32 = 0x701A;
    /// Les langues de Plume : LANG_FIRST + leur rang dans `plume_ui::lang::ALL`.
    pub const LANG_FIRST: u32 = 0x7600;
    pub const ABOUT: u32 = 0x701D;
    pub const SELECT_ALL: u32 = 0x701E;
    pub const EDIT_ADDRESS: u32 = 0x701F;
    pub const COPY_ADDRESS: u32 = 0x7020;
    pub const OPEN_LOCATION: u32 = 0x7021;
    /// Les versions gardées par Plume Backup.
    pub const VERSIONS: u32 = 0x70F0;
    pub const EXTRACT_HERE: u32 = 0x7022;
    pub const EXTRACT_TO: u32 = 0x7023;
    pub const COMPRESS: u32 = 0x7024;
    pub const COMPRESS_LOCKED: u32 = 0x7025;
    pub const CONTEXT_ENTRY: u32 = 0x7026;
    pub const DEFAULT_EXPLORER: u32 = 0x7027;
    pub const FILTER_ALL: u32 = 0x7028;
    pub const FILTER_FOLDERS: u32 = 0x7029;
    pub const MATCH_CASE: u32 = 0x702A;
    pub const MATCH_WORD: u32 = 0x702B;
    pub const MATCH_PATH: u32 = 0x702C;
    pub const MATCH_REGEX: u32 = 0x702D;
    pub const MATCH_CONTENT: u32 = 0x7052;
    pub const EXPORT: u32 = 0x702E;
    pub const FOLDER_SIZES: u32 = 0x702F;
    pub const CONNECT: u32 = 0x7030;
    /// Suivi des types de fichiers, dans l'ordre de `fex_core::query::KINDS`.
    pub const FILTER_KIND: u32 = 0x7040;
}

/// Ce que les filtres de date ajoutent à la recherche (syntaxe d'Everything) ; le premier : aucun filtre.
pub const DATE_FILTERS: [&str; 7] = ["", "dm:today", "dm:yesterday", "dm:thisweek", "dm:lastweek", "dm:thismonth", "dm:thisyear"];
/// Les filtres de taille : ils ne gardent que des fichiers (la taille d'un dossier n'est pas dans l'index).
pub const SIZE_FILTERS: [&str; 6] = ["", "size:empty file:", "size:<1mb file:", "size:1mb..100mb file:", "size:100mb..1gb file:", "size:>1gb file:"];

const K_RETURN: u16 = 0x0D;
const K_DELETE: u16 = 0x2E;
const K_APPS: u16 = 0x5D;
const K_F2: u16 = 0x71;
const K_F10: u16 = 0x79;

/// Redonne la main à l'application depuis un travail lancé par `Cx::after`.
/// Le rang de la langue réglée dans `plume_ui::lang::ALL` ; None : celle de Plume ou de Windows (« auto », ou un
/// code inconnu).
fn lang_index(setting: &str) -> Option<usize> {
    let code = setting.trim().to_ascii_lowercase();
    plume_ui::lang::ALL.iter().position(|l| l.1 == code)
}

/// Le code de la langue d'une entrée du menu Langue (None : pas une langue).
fn lang_of(id: u32) -> Option<&'static str> {
    plume_ui::lang::ALL.get(id.checked_sub(cmd::LANG_FIRST)? as usize).map(|l| l.1)
}

/// The address of a place, as the address bar takes it back: the folder a search was started from for its results.
/// None for This PC and for a search on the whole PC.
fn address_of(loc: &Location, everywhere: bool) -> Option<String> {
    match loc {
        Location::ThisPc => None,
        Location::Path(p) => Some(p.display().to_string()),
        Location::Search { from, .. } => from.as_ref().filter(|_| !everywhere).map(|p| p.display().to_string()),
        Location::Remote { server, path } => Some(Location::remote_url(server, path)),
    }
}

pub(super) fn with_app(win: &Window, f: impl FnOnce(&mut App, &mut Cx)) {
    win.with(|h, cx| {
        if let Some(app) = h.as_any().downcast_mut::<App>() {
            f(app, cx);
        }
    });
}

impl App {
    fn address(&self) -> Option<String> {
        address_of(&self.tab().loc, self.set.search_everywhere)
    }

    /// Lance un travail qui peut ouvrir des boîtes de dialogue, une fois l'événement en cours terminé.
    pub(super) fn later(&self, f: impl FnOnce(&Window) + Send + 'static) {
        self.win.sender().send(move |_, cx| cx.after(f));
    }

    // ───────────────────────── menus contextuels ─────────────────────────

    pub(super) fn context_menu(&mut self, id: Option<Id>, p: Pt, mods: Mods, cx: &mut Cx) {
        let at = self.win.to_screen(p);
        match id {
            Some(Id::Row(r)) => self.row_menu(r, at, mods.shift, cx),
            Some(Id::List) => self.background_menu(at, cx),
            Some(Id::Tab(i) | Id::TabClose(i)) => self.tab_menu(i, at, cx),
            Some(Id::Nav(i)) => self.nav_menu(Some(i), at, cx),
            Some(Id::NavBlank | Id::NavAdd) => self.nav_menu(None, at, cx),
            Some(Id::Crumb(i)) => {
                let Some(Location::Path(path)) = self.crumbs.get(i).cloned() else { return };
                let mut m = Menu::new();
                m.item(cmd::OPEN_TAB, self.s.open_new_tab).item(cmd::COPY_PATH, self.s.copy_path);
                cx.after(move |win| {
                    let picked = m.show(win, at, false);
                    with_app(win, |app, _| match picked {
                        Some(cmd::OPEN_TAB) => app.new_tab(Location::Path(path), false),
                        Some(cmd::COPY_PATH) => app.copy_paths(&[path]),
                        _ => {}
                    });
                });
            }
            Some(Id::Address) => {
                let mut m = Menu::new();
                if self.address().is_some() {
                    m.item(cmd::COPY_ADDRESS, self.s.copy_address);
                }
                m.item(cmd::EDIT_ADDRESS, self.s.edit_address);
                cx.after(move |win| {
                    let picked = m.show(win, at, false);
                    with_app(win, |app, _| match picked {
                        Some(cmd::COPY_ADDRESS) => {
                            if app.address().is_some_and(|a| ops::copy_text(app.win.hwnd, &a)) {
                                app.toast(app.s.copied_path.to_string());
                            }
                        }
                        Some(cmd::EDIT_ADDRESS) => app.start_address_edit(),
                        _ => {}
                    });
                });
            }
            _ => {}
        }
    }

    /// Menu d'un fichier ou de la sélection : celui de l'Explorateur, avec quelques entrées à nous en tête.
    fn row_menu(&mut self, row: usize, at: (i32, i32), extended: bool, cx: &mut Cx) {
        if matches!(self.tab().loc, Location::Remote { .. }) {
            return self.remote_row_menu(row, at, cx);
        }
        let s = self.s;
        let tab = self.tab();
        if row >= tab.rows() || tab.stale {
            return;
        }
        let paths = tab.selected_paths();
        let Some(first) = tab.path_of(row) else { return };
        if paths.is_empty() {
            return;
        }
        let it = tab.item(row);
        let single_dir = paths.len() == 1 && it.is_dir();
        let mut top: Vec<(u32, String)> = vec![];
        if single_dir {
            top.push((cmd::OPEN_TAB, s.open_new_tab.to_string()));
            top.push((super::side::OPEN_MINI, s.open_mini.to_string()));
            if it.drive.is_none() {
                let pinned = self.set.pinned.contains(&first);
                top.push(if pinned { (cmd::UNPIN, s.unpin.to_string()) } else { (cmd::PIN, s.pin.to_string()) });
            }
        }
        // des dossiers : ils peuvent aller dans une catégorie de la barre latérale
        if tab.selection_all_folders() && !matches!(tab.loc, Location::ThisPc) {
            top.push((cmd::ADD_TO_CATEGORY, s.add_to_category_dots.to_string()));
        }
        if matches!(tab.loc, Location::Search { .. }) && paths.len() == 1 {
            top.push((cmd::OPEN_LOCATION, s.open_location.to_string()));
        }
        if paths.len() == 1 && !it.is_dir() && archive::is_archive(&it.name) {
            top.push((cmd::EXTRACT_HERE, s.extract_here.to_string()));
            top.push((cmd::EXTRACT_TO, s.fill(s.extract_to, &[archive::stem(&it.name)])));
        }
        // (an archive holds the items of one folder)
        if it.drive.is_none() && !menu::mixed(&paths) {
            top.push((cmd::COMPRESS, s.compress.to_string()));
            top.push((cmd::COMPRESS_LOCKED, s.compress_password.to_string()));
        }
        let backup = (paths.len() == 1 && it.drive.is_none()).then(|| backups::for_path(&first)).flatten();
        if backup.is_some() {
            top.push((cmd::VERSIONS, s.previous_versions.to_string()));
        }
        top.push((cmd::COPY_PATH, s.copy_path.to_string()));
        // plusieurs dossiers : Windows n'a pas de menu pour eux, nos entrées font le nécessaire
        if menu::mixed(&paths) {
            top.push((cmd::DELETE, s.delete.to_string()));
            top.push((cmd::PROPERTIES, s.properties.to_string()));
        }
        let cats = self.categories_menu();
        // « Supprimer » du menu de l'Explorateur : comme la touche Suppr (voir verb), Ctrl+Z doit pouvoir le reprendre
        let since = super::undo::filetime_now().saturating_sub(2 * 10_000_000);
        cx.after(move |win| {
            let picked = menu::shell_menu(win, &paths, at, extended, &top);
            // « Ajouter à une catégorie… » : la liste des catégories s'ouvre au même endroit
            if matches!(picked, Picked::Own(cmd::ADD_TO_CATEGORY)) {
                if let Some(id) = cats.show(win, at, false) {
                    with_app(win, |app, cx| {
                        app.pick_category_for(id, paths);
                        cx.repaint();
                    });
                }
                return;
            }
            with_app(win, |app, _| match picked {
                Picked::Own(cmd::EXTRACT_HERE) => app.extract(first, false, None),
                Picked::Own(cmd::EXTRACT_TO) => app.extract(first, true, None),
                Picked::Own(cmd::COMPRESS) => app.compress(paths),
                Picked::Own(cmd::COMPRESS_LOCKED) => app.ask_new_password(paths),
                Picked::Own(cmd::OPEN_TAB) => app.new_tab(Location::Path(first), false),
                Picked::Own(super::side::OPEN_MINI) => {
                    let p = app.win.from_screen(at.0, at.1);
                    app.open_panel(first, p);
                }

                Picked::Own(cmd::PIN) => app.pin(first, true),
                Picked::Own(cmd::UNPIN) => app.pin(first, false),
                Picked::Own(cmd::COPY_PATH) => app.copy_paths(&paths),
                Picked::Own(cmd::OPEN_LOCATION) => app.open_location(&first),
                Picked::Own(cmd::VERSIONS) => {
                    if let Some(e) = backup.and_then(|exe| backups::show(&exe, &first).err()) {
                        app.toast(e.to_string());
                    }
                }
                Picked::Own(cmd::DELETE) => app.verb("delete", extended),
                Picked::Own(cmd::PROPERTIES) => app.verb("properties", false),
                Picked::Rename => app.start_rename(),
                Picked::Done(verb) => {
                    // vers la Corbeille (le menu étendu, Maj+clic droit, supprime pour de bon)
                    if verb == "delete" && !extended {
                        app.remember_binned(paths, since);
                    }
                    app.check_now();
                }
                _ => {}
            });
        });
    }

    /// Menu du fond de la liste : ce qui concerne le dossier ouvert.
    fn background_menu(&mut self, at: (i32, i32), cx: &mut Cx) {
        if matches!(self.tab().loc, Location::Remote { .. }) {
            return self.remote_background_menu(at, cx);
        }
        let s = self.s;
        let tab = self.tab();
        let in_folder = matches!(tab.loc, Location::Path(_));
        let mut m = Menu::new();
        m.item(cmd::REFRESH, s.refresh);
        if let Some(sort) = self.sort_menu() {
            m.sub(s.sort_by, sort);
        }
        if in_folder {
            m.sep().item(cmd::PASTE, s.paste).item(cmd::NEW_FOLDER, s.new_folder);
            if !self.undo.is_empty() {
                m.item(cmd::UNDO, s.undo);
            }
        }
        m.item(cmd::SELECT_ALL, s.select_all);
        m.sep().check(cmd::HIDDEN, s.show_hidden, self.set.show_hidden);
        if in_folder {
            m.sep().item(cmd::TERMINAL, s.open_terminal).item(cmd::PROPERTIES, s.properties);
        }
        cx.after(move |win| {
            if let Some(id) = m.show(win, at, false) {
                with_app(win, |app, cx| app.command(id, cx));
            }
        });
    }

    fn tab_menu(&mut self, i: usize, at: (i32, i32), cx: &mut Cx) {
        let s = self.s;
        let mut m = Menu::new();
        m.item(cmd::NEW_TAB, s.new_tab).item(cmd::DUP_TAB, s.duplicate_tab).sep().item(cmd::CLOSE_TAB, s.close_tab);
        m.add(cmd::CLOSE_OTHERS, s.close_others, false, self.tabs.len() > 1);
        let id = self.tabs[i].id;
        cx.after(move |win| {
            let picked = m.show(win, at, false);
            with_app(win, |app, cx| {
                let Some(i) = app.tabs.iter().position(|t| t.id == id) else { return };
                match picked {
                    Some(cmd::NEW_TAB) => app.new_tab(Location::ThisPc, true),
                    Some(cmd::DUP_TAB) => {
                        let loc = app.tabs[i].loc.clone();
                        app.cur = i;
                        app.new_tab(loc, true);
                    }
                    Some(cmd::CLOSE_TAB) => app.close_tab(i, cx),
                    Some(cmd::CLOSE_OTHERS) => {
                        app.end_edit(false);
                        let keep = app.tabs.remove(i);
                        app.tabs.iter().for_each(|t| t.cancel.store(true, std::sync::atomic::Ordering::Relaxed));
                        app.tabs = vec![keep];
                        app.cur = 0;
                        app.update_title();
                        app.check_now();
                    }
                    _ => {}
                }
                cx.repaint();
            });
        });
    }

    /// Menu « … » de la barre d'outils : affichage et réglages.
    pub(super) fn more_menu(&mut self, cx: &mut Cx) {
        let s = self.s;
        let Some(button) = self.hits.rect_of(|id| *id == Id::More) else { return };
        let at = self.win.to_screen(crate::ui::pt(button.right(), button.bottom() + 4.0));
        let mut theme = Menu::new();
        theme.check(cmd::THEME_SYSTEM, s.theme_system, self.set.theme == "system");
        theme.check(cmd::THEME_DARK, s.theme_dark, self.set.theme == "dark");
        theme.check(cmd::THEME_LIGHT, s.theme_light, self.set.theme == "light");
        // « Système », puis chaque langue de Plume sous son propre nom
        let chosen = lang_index(&self.set.lang);
        let mut language = Menu::new();
        language.check(cmd::LANG_AUTO, s.theme_system, chosen.is_none());
        for (k, l) in plume_ui::lang::ALL.iter().enumerate() {
            language.check(cmd::LANG_FIRST + k as u32, l.2, chosen == Some(k));
        }
        let mut m = Menu::new();
        m.item(cmd::NEW_TAB, s.new_tab)
            .item(cmd::CONNECT, s.sftp_connect)
            .sep()
            .check(cmd::HIDDEN, s.show_hidden, self.set.show_hidden)
            .check(cmd::EXT, s.show_ext, !self.set.hide_ext)
            .check(cmd::FOLDER_SIZES, s.folder_sizes, self.set.folder_sizes)
            .check(cmd::PREVIEW, s.preview_pane, self.set.preview)
            .check(cmd::SHOW_RECENT, s.show_recent, self.set.show_recent)
            .sep()
            .sub(s.view, self.view_items())
            .sub(s.theme, theme)
            .sub(s.language, language);
        // Plume FEx dans Windows : entrée du clic droit, explorateur par défaut (jamais pendant un essai)
        if let (Some(classes), Ok(exe)) = (Classes::user(), std::env::current_exe()) {
            m.sep().check(cmd::CONTEXT_ENTRY, s.ctx_entry, classes.has_entry(&exe)).check(cmd::DEFAULT_EXPLORER, s.default_explorer, classes.is_default(&exe));
        }
        m.sep().item(cmd::ABOUT, s.about);
        cx.after(move |win| {
            if let Some(id) = m.show(win, at, true) {
                with_app(win, |app, cx| app.command(id, cx));
            }
        });
    }

    /// Les tailles de la vue, comme le menu « Affichage » de l'Explorateur.
    fn view_items(&self) -> Menu {
        let s = self.s;
        let mut m = Menu::new();
        for (k, label) in [s.view_xl, s.view_large, s.view_medium, s.view_small].into_iter().enumerate() {
            m.check(cmd::VIEW_SIZE + k as u32, label, self.set.thumbs && self.set.icon_size as usize == k);
        }
        m.check(cmd::VIEW_DETAILS, s.view_details, !self.set.thumbs);
        // en icônes, il n'y a pas d'en-têtes de colonnes : le tri se choisit ici
        if let Some(sort) = self.sort_menu() {
            m.sep().sub(s.sort_by, sort);
        }
        m
    }

    /// Le menu « Trier par » du dossier ouvert ou des résultats de recherche (rien ailleurs).
    fn sort_menu(&self) -> Option<Menu> {
        let s = self.s;
        let tab = self.tab();
        let mut sort = Menu::new();
        let asc = match tab.loc {
            Location::Path(_) | Location::Remote { .. } => {
                sort.check(cmd::SORT_NAME, s.col_name, tab.sort == SortKey::Name)
                    .check(cmd::SORT_DATE, s.col_date, tab.sort == SortKey::Modified)
                    .check(cmd::SORT_CREATED, s.col_created, tab.sort == SortKey::Created)
                    .check(cmd::SORT_TYPE, s.col_type, tab.sort == SortKey::Type)
                    .check(cmd::SORT_SIZE, s.col_size, tab.sort == SortKey::Size);
                tab.asc
            }
            Location::Search { .. } => {
                let (key, asc) = tab.search_sort;
                sort.check(cmd::SORT_NAME, s.col_name, key == SortKey::Name)
                    .check(cmd::SORT_DATE, s.col_date, key == SortKey::Modified)
                    .check(cmd::SORT_SIZE, s.col_size, key == SortKey::Size)
                    .check(cmd::SORT_FOLDER, s.col_folder, key == SortKey::Path);
                asc
            }
            Location::ThisPc => return None,
        };
        sort.sep().check(cmd::ASC, s.ascending, asc).check(cmd::DESC, s.descending, !asc);
        Some(sort)
    }

    /// Le menu du bouton « Affichage ».
    pub(super) fn view_menu(&mut self, cx: &mut Cx) {
        let Some(button) = self.hits.rect_of(|id| *id == Id::ViewMenu) else { return };
        let at = self.win.to_screen(crate::ui::pt(button.right(), button.bottom() + 4.0));
        let m = self.view_items();
        cx.after(move |win| {
            if let Some(id) = m.show(win, at, true) {
                with_app(win, |app, cx| app.command(id, cx));
            }
        });
    }

    /// Menu du bandeau de recherche : le type d'éléments à garder, les façons de comparer, l'export.
    pub(super) fn filter_menu(&mut self, cx: &mut Cx) {
        let s = self.s;
        let Some(button) = self.hits.rect_of(|id| *id == Id::Filter) else { return };
        let at = self.win.to_screen(crate::ui::pt(button.right(), button.bottom() + 4.0));
        let o = self.search_opts;
        let mut m = Menu::new();
        m.check(cmd::FILTER_ALL, s.filter_all, o.kind == Kind::All);
        // l'ordre d'Everything : audio, compressé, document, exécutable, dossier, image, vidéo
        for (k, (kind, _)) in KINDS.iter().enumerate() {
            if *kind == "pic" {
                m.check(cmd::FILTER_FOLDERS, s.kind_folder, o.kind == Kind::Folders);
            }
            m.check(cmd::FILTER_KIND + k as u32, s.kinds[k], o.kind == Kind::Files(k));
        }
        let mut date = Menu::new();
        for (k, label) in self.date_labels().into_iter().enumerate() {
            date.check(cmd::DATE_FILTER + k as u32, label, self.search_date == k);
        }
        let mut size = Menu::new();
        for (k, label) in self.size_labels().into_iter().enumerate() {
            size.check(cmd::SIZE_FILTER + k as u32, label, self.search_size == k);
        }
        m.sep().sub(s.date_modified, date).sub(s.col_size, size);
        m.sep()
            .check(cmd::MATCH_CASE, s.match_case, o.case)
            .check(cmd::MATCH_WORD, s.match_word, o.word)
            .check(cmd::MATCH_PATH, s.match_path, o.path)
            .check(cmd::MATCH_REGEX, s.match_regex, o.regex)
            .check(cmd::MATCH_CONTENT, s.match_content, o.content);
        if self.filtered() {
            m.sep().item(cmd::CLEAR_FILTERS, s.clear_filters);
        }
        m.sep().item(cmd::EXPORT, s.export_results);
        cx.after(move |win| {
            if let Some(id) = m.show(win, at, true) {
                with_app(win, |app, cx| app.command(id, cx));
            }
        });
    }

    /// Les noms des filtres de date, dans l'ordre de `DATE_FILTERS`.
    pub(super) fn date_labels(&self) -> [&'static str; 7] {
        let s = self.s;
        [s.any_time, s.today, s.yesterday, s.this_week, s.last_week, s.this_month, s.this_year]
    }

    /// Les noms des filtres de taille, dans l'ordre de `SIZE_FILTERS`.
    pub(super) fn size_labels(&self) -> [&'static str; 6] {
        let s = self.s;
        [s.any_size, s.size_empty, s.size_small, s.size_medium, s.size_large, s.size_huge]
    }

    /// Ce que les filtres de date et de taille ajoutent au texte cherché.
    pub(super) fn search_extra(&self) -> String {
        let mut extra = String::new();
        for f in [DATE_FILTERS.get(self.search_date), SIZE_FILTERS.get(self.search_size)].into_iter().flatten().filter(|f| !f.is_empty()) {
            extra.push(' ');
            extra.push_str(f);
        }
        extra
    }

    /// Un filtre est-il actif (type, date, taille, façon de comparer) ?
    pub(super) fn filtered(&self) -> bool {
        self.search_opts != Options::default() || self.search_date != 0 || self.search_size != 0
    }

    fn set_search_filters(&mut self, date: usize, size: usize) {
        if (self.search_date, self.search_size) != (date, size) {
            (self.search_date, self.search_size) = (date, size);
            if matches!(self.tab().loc, Location::Search { .. }) {
                self.run_search(self.cur);
            }
        }
    }

    /// Change les réglages du bandeau de recherche et relance la recherche en cours.
    fn set_search_opts(&mut self, o: Options) {
        if self.search_opts != o {
            self.search_opts = o;
            if matches!(self.tab().loc, Location::Search { .. }) {
                self.run_search(self.cur);
            }
        }
    }

    /// Enregistre tous les résultats de la recherche en cours dans un fichier CSV choisi par l'utilisateur.
    fn export_results(&mut self, cx: &mut Cx) {
        let tab = self.tab();
        let Location::Search { query, from } = &tab.loc else { return };
        let (key, asc) = tab.search_sort;
        let req = search::Request {
            tab: tab.id,
            generation: tab.generation,
            query: query.clone(),
            extra: self.search_extra(),
            scope: if self.set.search_everywhere { None } else { from.clone() },
            order: search_order(key),
            descending: !asc,
            cancel: Arc::new(AtomicBool::new(false)),
            options: self.search_opts,
        };
        let (shared, s, hwnd) = (self.ix.clone(), self.s, self.win.hwnd);
        cx.after(move |win| {
            let Some(file) = shell::dialogs::save_as(hwnd, s.export_title, "Plume FEx.csv", "csv", &[(s.csv_files, "*.csv")]) else { return };
            let sender = win.sender();
            std::thread::spawn(move || {
                let text = match search::export(&shared, &req, &file) {
                    Ok(rows) => s.fill(s.exported, &[&s.count(rows as u64, s.results)]),
                    Err(_) => s.export_failed.to_string(),
                };
                sender.send(move |h, _| {
                    if let Some(app) = h.as_any().downcast_mut::<App>() {
                        app.toast(text);
                    }
                });
            });
        });
    }

    /// Exécute une de nos commandes de menu.
    pub(super) fn command(&mut self, id: u32, cx: &mut Cx) {
        let o = self.search_opts;
        match id {
            cmd::FILTER_ALL => self.set_search_opts(Options { kind: Kind::All, ..o }),
            cmd::FILTER_FOLDERS => self.set_search_opts(Options { kind: Kind::Folders, ..o }),
            id if (cmd::FILTER_KIND..cmd::FILTER_KIND + KINDS.len() as u32).contains(&id) => {
                self.set_search_opts(Options { kind: Kind::Files((id - cmd::FILTER_KIND) as usize), ..o })
            }
            cmd::MATCH_CASE => self.set_search_opts(Options { case: !o.case, ..o }),
            cmd::MATCH_WORD => self.set_search_opts(Options { word: !o.word, ..o }),
            cmd::MATCH_PATH => self.set_search_opts(Options { path: !o.path, ..o }),
            cmd::MATCH_REGEX => self.set_search_opts(Options { regex: !o.regex, ..o }),
            cmd::MATCH_CONTENT => self.set_search_opts(Options { content: !o.content, ..o }),
            cmd::EXPORT => self.export_results(cx),
            id if (cmd::DATE_FILTER..cmd::DATE_FILTER + DATE_FILTERS.len() as u32).contains(&id) => {
                self.set_search_filters((id - cmd::DATE_FILTER) as usize, self.search_size)
            }
            id if (cmd::SIZE_FILTER..cmd::SIZE_FILTER + SIZE_FILTERS.len() as u32).contains(&id) => {
                self.set_search_filters(self.search_date, (id - cmd::SIZE_FILTER) as usize)
            }
            cmd::CLEAR_FILTERS => {
                (self.search_opts, self.search_date, self.search_size) = (Options::default(), 0, 0);
                if matches!(self.tab().loc, Location::Search { .. }) {
                    self.run_search(self.cur);
                }
            }
            cmd::FOLDER_SIZES => self.set_folder_sizes(!self.set.folder_sizes),
            cmd::CONNECT => self.ask_server(),
            cmd::REFRESH => self.refresh(),
            cmd::SORT_NAME => self.set_sort(Some(SortKey::Name), None),
            cmd::SORT_DATE => self.set_sort(Some(SortKey::Modified), None),
            cmd::SORT_TYPE => self.set_sort(Some(SortKey::Type), None),
            cmd::SORT_SIZE => self.set_sort(Some(SortKey::Size), None),
            cmd::SORT_CREATED => self.set_sort(Some(SortKey::Created), None),
            cmd::SORT_FOLDER => self.set_sort(Some(SortKey::Path), None),
            cmd::ASC => self.set_sort(None, Some(true)),
            cmd::DESC => self.set_sort(None, Some(false)),
            cmd::PASTE => self.paste(),
            cmd::NEW_FOLDER => self.new_folder(),
            cmd::SELECT_ALL => self.tab_mut().select_all(),
            cmd::HIDDEN => self.set_show_hidden(!self.set.show_hidden),
            cmd::PREVIEW => self.toggle_preview(),
            cmd::SHOW_RECENT => self.show_recent(!self.set.show_recent),
            cmd::UNDO => self.undo_last(),
            id if (cmd::VIEW_SIZE..cmd::VIEW_SIZE + 4).contains(&id) => self.set_view(Some((id - cmd::VIEW_SIZE) as u8)),
            cmd::VIEW_DETAILS => self.set_view(None),
            cmd::EXT => {
                self.set.hide_ext = !self.set.hide_ext;
                self.set.save();
            }
            cmd::TERMINAL => {
                if let Some(dir) = self.tab().loc.path().map(|p| p.to_path_buf()) {
                    let hwnd = self.win.hwnd;
                    cx.after(move |_| {
                        shell::open_terminal(hwnd, &dir);
                    });
                }
            }
            cmd::PROPERTIES => {
                if let Some(dir) = self.tab().loc.path().map(|p| p.to_path_buf()) {
                    cx.after(move |win| {
                        menu::invoke(win, &[dir], "properties", false);
                    });
                }
            }
            cmd::NEW_TAB => self.new_tab(Location::ThisPc, true),
            cmd::THEME_SYSTEM | cmd::THEME_DARK | cmd::THEME_LIGHT => {
                self.set.theme = match id {
                    cmd::THEME_DARK => "dark",
                    cmd::THEME_LIGHT => "light",
                    _ => "system",
                }
                .to_string();
                self.set.own_theme = true;
                self.set.save();
                self.apply_theme();
            }
            id if id == cmd::LANG_AUTO || lang_of(id).is_some() => {
                self.set.lang = lang_of(id).unwrap_or("auto").to_string();
                self.set.own_lang = true;
                self.set.save();
                self.s = i18n::strings(self.set.language());
                self.rebuild_nav();
                self.update_title();
            }
            cmd::ABOUT => self.toast(format!("Plume FEx {}", env!("CARGO_PKG_VERSION"))),
            cmd::CONTEXT_ENTRY | cmd::DEFAULT_EXPLORER => self.windows_integration(id == cmd::DEFAULT_EXPLORER),
            _ => {}
        }
        cx.repaint();
    }

    /// Inscrit ou retire Plume FEx dans Windows : `default` bascule l'option « explorateur par défaut », sinon
    /// c'est l'entrée du clic droit. Tout s'écrit dans le registre de l'utilisateur et se défait.
    fn windows_integration(&mut self, default: bool) {
        let (Some(classes), Ok(exe)) = (Classes::user(), std::env::current_exe()) else { return };
        let s = self.s;
        let was_default = classes.is_default(&exe);
        let message = if default && !was_default {
            match classes.make_default(&exe, s.open_in_fex) {
                Some(backup) => {
                    // une sauvegarde déjà gardée (réglage activé puis réinscrit) reste la bonne
                    self.set.explorer_backup.get_or_insert(backup);
                    s.default_on
                }
                None => s.registry_failed,
            }
        } else if default || was_default {
            // on quitte le rôle d'explorateur par défaut (demandé, ou parce que l'entrée du clic droit s'en va)
            classes.restore(&self.set.explorer_backup.take().unwrap_or_default());
            if !default {
                classes.set_entry(&exe, s.open_in_fex, false);
            }
            s.default_off
        } else {
            let on = !classes.has_entry(&exe);
            if classes.set_entry(&exe, s.open_in_fex, on) { "" } else { s.registry_failed }
        };
        self.set.save();
        if !message.is_empty() {
            self.toast(message.to_string());
        }
    }

    fn set_sort(&mut self, key: Option<SortKey>, asc: Option<bool>) {
        let tab = self.tab_mut();
        // résultats de recherche : l'index les retrie tous
        if matches!(tab.loc, Location::Search { .. }) {
            let (k, a) = tab.search_sort;
            tab.search_sort = (key.unwrap_or(k), asc.unwrap_or(a));
            self.run_search(self.cur);
            return;
        }
        tab.sort = key.unwrap_or(tab.sort);
        tab.asc = asc.unwrap_or(tab.asc);
        tab.resort();
        self.keep_sort();
        if let Some(f) = self.tab().focus {
            self.reveal(f);
        }
    }

    // ───────────────────────── actions sur la sélection ─────────────────────────

    pub(super) fn copy_paths(&mut self, paths: &[PathBuf]) {
        if !paths.is_empty() && ops::copy_text(self.win.hwnd, &ops::paths_text(paths)) {
            self.toast(self.s.copied_path.to_string());
        }
    }

    /// Ajoute ou retire un dossier de la barre latérale.
    pub(super) fn pin(&mut self, path: PathBuf, on: bool) {
        self.set.pinned.retain(|p| *p != path);
        if on {
            self.set.pinned.push(path);
        }
        self.set.save();
        self.reload_places();
    }

    /// Ouvre le dossier d'un résultat de recherche, en y sélectionnant l'élément.
    fn open_location(&mut self, path: &std::path::Path) {
        let Some(parent) = path.parent() else { return };
        let name = super::model::leaf(path);
        self.go(Location::Path(parent.to_path_buf()), Some(Restore { select: vec![name.clone()], focus: Some(name), ..Default::default() }), true);
    }

    /// Commande du shell (« copy », « cut », « delete », « properties ») sur la sélection.
    fn verb(&mut self, verb: &'static str, shift: bool) {
        let tab = self.tab();
        if tab.stale {
            return;
        }
        let paths = tab.selected_paths();
        if paths.is_empty() {
            return;
        }
        // la Corbeille note l'heure de chaque suppression : seules celles d'après ce moment pourront revenir (avec
        // deux secondes de marge pour l'horloge)
        let since = super::undo::filetime_now().saturating_sub(2 * 10_000_000);
        self.later(move |win| {
            menu::invoke(win, &paths, verb, shift);
            with_app(win, |app, _| {
                // vers la Corbeille (pas Maj+Suppr) : ce qui a disparu pourra revenir avec Ctrl+Z
                if verb == "delete" && !shift {
                    app.remember_binned(paths, since);
                }
                app.check_now();
            });
        });
    }

    /// Colle le presse-papiers dans le dossier ouvert.
    pub(super) fn paste(&mut self) {
        let Some(dir) = self.tab().loc.path().map(|p| p.to_path_buf()) else { return };
        // ce que le collage va créer : les noms qui n'existent pas encore ici (un doublon renommé n'est pas suivi)
        let hwnd = self.win.hwnd;
        let moved = ops::clipboard_cut(hwnd);
        let files = ops::clipboard_files(hwnd);
        // pas de fichiers mais une image (une capture d'écran, une image copiée du navigateur) : elle devient un fichier
        if files.is_empty()
            && let Some(picture) = shell::clip_image::read(hwnd)
        {
            return self.paste_picture(&dir, &picture);
        }
        let items: Vec<(PathBuf, PathBuf)> = files
            .into_iter()
            .filter_map(|from| {
                let to = dir.join(from.file_name()?);
                (!to.exists() && from.parent() != Some(dir.as_path())).then_some((from, to))
            })
            .collect();
        self.later(move |win| {
            menu::invoke(win, &[dir], "paste", false);
            with_app(win, |app, _| {
                // noted once the paste has run, and only what it made (a cancelled or failed paste leaves nothing)
                if let Some(u) = super::undo::paste_record(moved, items) {
                    app.remember(u);
                }
                app.check_now()
            });
        });
    }

    /// Enregistre l'image du presse-papiers dans le dossier, sélectionnée, avec son nom ouvert à la saisie.
    fn paste_picture(&mut self, dir: &Path, picture: &[u8]) {
        let base = self.s.pasted_image;
        let name = (1..).map(|n| if n == 1 { format!("{base}.png") } else { format!("{base} ({n}).png") }).find(|n| !dir.join(n).exists()).unwrap_or_default();
        let to = dir.join(&name);
        match shell::clip_image::save(&self.preview_wic(), picture, &to) {
            Ok(()) => {
                self.remember(Undo::Pasted { moved: false, items: vec![(PathBuf::new(), to)] });
                let i = self.cur;
                let tab = self.tab_mut();
                tab.filter.clear();
                tab.restore = Some(Restore { select: vec![name.clone()], focus: Some(name), rename: true, ..Default::default() });
                self.load(i);
            }
            Err(e) => self.toast(e.to_string()),
        }
    }

    pub(super) fn new_folder(&mut self) {
        let Some(dir) = self.tab().loc.path().map(|p| p.to_path_buf()) else { return };
        self.end_edit(true);
        match ops::new_folder(&dir, self.s.new_folder) {
            Ok(name) => {
                self.remember(Undo::NewFolder(dir.join(&name)));
                let i = self.cur;
                let tab = self.tab_mut();
                tab.filter.clear();
                tab.restore = Some(Restore { select: vec![name.clone()], focus: Some(name), rename: true, ..Default::default() });
                self.load(i);
            }
            Err(e) => self.toast(e.to_string()),
        }
    }

    // ───────────────────────── archives ─────────────────────────

    /// Lance un travail de fond sur le dossier `dir` ; à la fin, l'élément dont il renvoie le nom y est sélectionné.
    /// `asking` : l'archive en cours d'extraction, pour demander son mot de passe s'il manque ou s'il est faux.
    fn job(&mut self, label: String, dir: PathBuf, asking: Option<(PathBuf, bool)>, work: impl FnOnce(&Work) -> Result<String, Failure> + Send + 'static) {
        let (id, going) = self.begin(label, true);
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let awake = plume_ui::awake::pc("Plume FEx");
            // ce qu'une extraction interrompue (panne, courant coupé) avait laissé ici
            crate::shell::undo::quietly_to_bin(&archive::abandoned(&dir));
            let result = work(&going);
            let left = going.left_out();
            drop((going, awake));
            sender.send(move |h, _| {
                if let Some(app) = h.as_any().downcast_mut::<App>() {
                    app.job_done(id, &dir, asking, result, &left);
                }
            });
        });
    }

    fn job_done(&mut self, id: u64, dir: &Path, asking: Option<(PathBuf, bool)>, result: Result<String, Failure>, left: &Left) {
        self.end(id);
        match (result, asking) {
            (Ok(name), _) => {
                if let Some(i) = self.tabs.iter().position(|t| t.loc.path() == Some(dir)) {
                    self.tabs[i].restore = Some(Restore { select: vec![name.clone()], focus: Some(name), ..Default::default() });
                    self.load(i);
                }
                if let Some(text) = self.s.left_out(left) {
                    self.toast(text);
                }
            }
            // archive protégée : la boîte de dialogue demande le mot de passe, puis l'extraction reprend
            (Err(Failure::NeedPassword), Some((archive, to_folder))) => self.ask_password(archive, to_folder, false),
            (Err(Failure::WrongPassword), Some((archive, to_folder))) => self.ask_password(archive, to_folder, true),
            (Err(Failure::NeedWinRar), _) => self.toast(self.s.need_winrar.to_string()),
            (Err(Failure::TooBig { need, free }), _) => self.toast(self.s.fill(self.s.too_big, &[&self.s.size(need), &self.s.size(free)])),
            (Err(Failure::Grew), _) => self.toast(self.s.grew.to_string()),
            (Err(Failure::DiskFull), _) => self.toast(self.s.disk_full.to_string()),
            (Err(Failure::LockedMethod), _) => self.toast(self.s.locked_method.to_string()),
            (Err(Failure::Locked), _) => self.toast(self.s.locked_kind.to_string()),
            (Err(Failure::DamagedOrWrong), _) => self.toast(self.s.damaged_or_wrong.to_string()),
            (Err(Failure::WinRar(code)), _) => self.toast(self.s.fill(self.s.winrar_failed, &[&code.to_string()])),
            (Err(Failure::RarCreate(code)), _) => self.toast(self.s.fill(self.s.winrar_create_failed, &[&code.to_string()])),
            (Err(Failure::Stopped), _) => self.toast(self.s.stopped.to_string()),
            (Err(Failure::Message(message)), _) => self.toast(message),
            (Err(_), None) => self.toast(self.s.pw_wrong.to_string()),
        }
        self.win.repaint();
    }

    /// Extrait une archive à côté d'elle : dans un dossier à son nom, ou directement (des noms déjà pris : une question).
    pub(super) fn extract(&mut self, archive: PathBuf, to_folder: bool, password: Option<String>) {
        let Some(dir) = archive.parent().map(Path::to_path_buf) else { return };
        let name = leaf(&archive);
        let label = self.s.fill(self.s.extracting, &[&name]);
        let folder = ops::free_name(&dir, archive::stem(&name));
        let (d, a) = (dir.clone(), archive.clone());
        let sender = self.win.sender();
        self.job(label, dir, Some((archive, to_folder)), move |work| {
            if to_folder {
                return archive::extract_new(&a, &d.join(&folder), password.as_deref(), work).map(|_| folder);
            }
            // la fenêtre pose la question, ce fil attend la réponse
            let ask = |names: Vec<String>| {
                let (reply, answer) = mpsc::channel();
                sender.send(move |h, _| {
                    if let Some(app) = h.as_any().downcast_mut::<App>() {
                        app.ask_in_turn(SheetKind::Taken { names, reply });
                    }
                });
                answer.recv().ok()
            };
            archive::extract_here(&a, &d, password.as_deref(), work, ask).map(|_| name)
        });
    }

    /// Les éléments à compresser, leur dossier, et un nom d'archive libre. None if they are in several folders: an archive
    /// that lacks some of them is never made.
    fn archive_plan(paths: &[PathBuf], ext: &str) -> Option<(PathBuf, Vec<String>, String)> {
        if menu::mixed(paths) {
            return None;
        }
        let dir = paths.first()?.parent()?.to_path_buf();
        let names: Vec<String> = paths.iter().map(|p| leaf(p)).collect();
        let base = if names.len() == 1 { archive::stem(&names[0]).to_string() } else { leaf(&dir) };
        let mut out = format!("{base}.{ext}");
        let mut n = 2;
        while dir.join(&out).exists() {
            out = format!("{base} ({n}).{ext}");
            n += 1;
        }
        Some((dir, names, out))
    }

    /// Compresse des éléments d'un même dossier dans un fichier ZIP à côté d'eux.
    pub(super) fn compress(&mut self, paths: Vec<PathBuf>) {
        let Some((dir, names, out)) = Self::archive_plan(&paths, "zip") else { return };
        let label = self.s.fill(self.s.compressing, &[&out]);
        let d = dir.clone();
        self.job(label, dir, None, move |work| archive::compress(&d.join(&out), &d, &names, work).map(|_| out));
    }

    /// Compresse des éléments d'un même dossier dans une archive protégée par mot de passe.
    pub(super) fn compress_locked(&mut self, paths: Vec<PathBuf>, password: String, format: Format) {
        let ext = match format {
            Format::Zip => "zip",
            Format::SevenZ => "7z",
            Format::Rar => "rar",
        };
        let Some((dir, names, out)) = Self::archive_plan(&paths, ext) else { return };
        let label = self.s.fill(self.s.compressing, &[&out]);
        let d = dir.clone();
        self.job(label, dir, None, move |work| archive::compress_locked(&d.join(&out), &d, &names, &password, format, work).map(|_| out));
    }

    // ───────────────────────── renommer ─────────────────────────

    /// Ouvre le champ de saisie sur le nom de l'élément sélectionné.
    pub fn start_rename(&mut self) {
        self.end_edit(true);
        let tab = self.tab();
        if tab.stale || tab.loc == Location::ThisPc {
            return;
        }
        // plusieurs éléments : une boîte montre leurs nouveaux noms avant de les donner
        if tab.sel_count > 1 && !matches!(tab.loc, Location::Remote { .. }) {
            return self.ask_names();
        }
        let row = tab.focus.filter(|&f| f < tab.rows() && tab.item(f).sel).or_else(|| tab.selected_rows().first().copied());
        let Some(row) = row else { return };
        self.reveal(row);
        let r = self.rename_rect(row);
        let tab = self.tab();
        let it = tab.item(row);
        let name = it.name.clone();
        // la sélection couvre le nom sans l'extension, comme dans l'Explorateur
        let ext = it.ext().len();
        let stem = if ext > 0 { name.len() - ext - 1 } else { name.len() };
        // (what the list does not show of the name is not in the field either)
        let hidden = name[super::view::display_name(it, self.set.hide_ext).len()..].to_string();
        let (text, select) = (name[..name.len() - hidden.len()].to_string(), name[..stem].encode_utf16().count());
        let path = if matches!(tab.loc, Location::Remote { .. }) { None } else { tab.path_of(row) };
        self.edit = Some(EditKind::Rename { tab: tab.id, name, path, hidden });
        self.edit_rect = r;
        self.win.edit_show(r, &text, &self.edit_style(self.theme.solid, Some((0, select)), ""));
        self.win.repaint();
    }

    /// Where the name of `row` is written: the field goes over it.
    fn rename_rect(&self, row: usize) -> Rect {
        if self.set.thumbs {
            return self.tile_name_rect(row);
        }
        let (_, x, w) = self.columns()[0];
        let y = self.lay.list.y + LIST_TOP + row as f32 * ROW_H - self.tab().scroll;
        rect(x + 30.0, y + 3.0, (w - 40.0).max(40.0), ROW_H - 6.0)
    }

    /// Where the field of a rename goes now: the window, the view or the preview pane may have changed under it. The list
    /// moves when that leaves the item out of sight.
    pub(super) fn rename_place(&mut self) -> Option<Rect> {
        let Some(EditKind::Rename { tab: id, name, path, .. }) = &self.edit else { return None };
        let tab = self.tab();
        let is = |r: usize| tab.item(r).name == *name && path.as_ref().is_none_or(|p| tab.path_of(r).as_ref() == Some(p));
        if tab.id != *id {
            return None;
        }
        let row = tab.focus.filter(|&f| f < tab.rows() && is(f)).or_else(|| (0..tab.rows()).find(|&r| is(r)))?;
        let (l, r) = (self.lay.list, self.rename_rect(row));
        if r.y < l.y || r.bottom() > l.bottom() {
            self.reveal(row);
            return Some(self.rename_rect(row));
        }
        Some(r)
    }

    /// Gives its new name to the file whose field was open: `path` itself, not whichever row bears the name `old` now.
    pub(super) fn commit_rename(&mut self, tab_id: u64, old: &str, path: Option<PathBuf>, hidden: &str, typed: &str) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) else { return };
        // extension masquée : elle n'était pas dans le champ, on la remet
        let new = format!("{}{hidden}", typed.trim());
        if typed.trim().is_empty() || new == old {
            return;
        }
        if !ops::valid_name(&new) {
            self.toast(self.s.fill(self.s.invalid_name, &[ops::FORBIDDEN]));
            return;
        }
        let Some(path) = path else {
            // a server, where a name is enough: a tab shows one folder
            if matches!(tab.loc, Location::Remote { .. }) && tab.row_of(old).is_some() {
                self.remote_rename(old, &new);
            }
            return;
        };
        let hwnd = self.win.hwnd.0 as isize;
        self.later(move |win| {
            let taken = undo::name_taken(&path, &new);
            let ok = ops::rename(windows::Win32::Foundation::HWND(hwnd as _), &path, &new);
            let now = path.with_file_name(&new);
            with_app(win, |app, _| {
                if ok && let Some(u) = undo::rename_record(&path, &new, taken) {
                    app.remember(u);
                }
                app.ix.look_again(path.parent().map(PathBuf::from));
                let Some(i) = app.tabs.iter().position(|t| t.id == tab_id) else { return };
                if ok {
                    let tab = &mut app.tabs[i];
                    // (a click on another file is what closed the field: that one stays selected)
                    let still = tab.selected_paths() == [path.clone()];
                    tab.restore = Some(match still {
                        true => Restore {
                            select: vec![new.clone()],
                            focus: Some(new),
                            scroll: Some(tab.target),
                            rename: false,
                            paths: vec![now.clone()],
                            focus_path: Some(now),
                        },
                        false => tab.snapshot(),
                    });
                    app.load(i);
                }
            });
        });
    }

    // ───────────────────────── clavier ─────────────────────────

    /// Touches des opérations sur les fichiers. Renvoie vrai si la touche a été comprise.
    /// Une taille d'icônes (0 très grandes … 3 petites), ou les détails (None).
    pub(super) fn set_view(&mut self, size: Option<u8>) {
        self.set.thumbs = size.is_some();
        if let Some(k) = size {
            self.set.icon_size = k.min(3);
        }
        self.set.save();
        let tab = self.tab_mut();
        (tab.scroll, tab.target) = (0.0, 0.0);
        if let Some(f) = self.tab().focus {
            self.reveal(f);
        }
        self.win.repaint();
    }

    /// Ouvre ou ferme le volet d'aperçu (Alt+P, comme dans l'Explorateur).
    pub(super) fn toggle_preview(&mut self) {
        self.set.preview = !self.set.preview;
        self.set.save();
        self.win.repaint();
    }

    pub(super) fn key_more(&mut self, vk: u16, mods: Mods, cx: &mut Cx) -> bool {
        let Mods { ctrl, shift, alt } = mods;
        let letter = |c: char| vk == c as u16;
        // Ctrl+Maj+1 à 4 : très grandes, grandes, moyennes, petites icônes ; Ctrl+Maj+6 : détails (l'Explorateur)
        if ctrl
            && shift
            && !alt
            && let Some(k) = ['1', '2', '3', '4', '6'].iter().position(|c| letter(*c))
        {
            self.set_view(if k == 4 { None } else { Some(k as u8) });
            cx.repaint();
            return true;
        }
        if alt && !ctrl && !shift && letter('P') {
            self.toggle_preview();
            cx.repaint();
            return true;
        }
        // sur un serveur : supprimer demande confirmation (pas de corbeille), coller envoie des fichiers
        if matches!(self.tab().loc, Location::Remote { .. }) {
            match vk {
                K_F2 => self.start_rename(),
                K_DELETE => self.remote_ask_delete(),
                _ if letter('V') && ctrl => self.remote_paste(),
                _ if letter('N') && ctrl && shift => self.remote_new_folder(),
                K_APPS => self.keyboard_menu(cx),
                K_F10 if shift => self.keyboard_menu(cx),
                // copier, couper, propriétés : rien de tel ici pour l'instant
                _ if (letter('C') || letter('X')) && ctrl => {}
                K_RETURN if alt => {}
                _ => return false,
            }
            cx.repaint();
            return true;
        }
        match vk {
            K_F2 => self.start_rename(),
            K_DELETE => self.verb("delete", shift),
            _ if letter('C') && ctrl && shift => {
                let paths = self.tab().selected_paths();
                self.copy_paths(&paths);
            }
            _ if letter('Z') && ctrl && !shift => self.undo_last(),
            _ if letter('C') && ctrl => self.verb("copy", false),
            _ if letter('X') && ctrl => self.verb("cut", false),
            _ if letter('V') && ctrl => self.paste(),
            _ if letter('N') && ctrl && shift => self.new_folder(),
            K_RETURN if alt => {
                if self.tab().sel_count > 0 {
                    self.verb("properties", false);
                } else {
                    self.command(cmd::PROPERTIES, cx);
                }
            }
            K_APPS => self.keyboard_menu(cx),
            K_F10 if shift => self.keyboard_menu(cx),
            _ => return false,
        }
        cx.repaint();
        true
    }

    /// Touche Menu : le menu contextuel s'ouvre sur la ligne active.
    fn keyboard_menu(&mut self, cx: &mut Cx) {
        let l = self.lay.list;
        let tab = self.tab();
        match tab.focus.filter(|&f| f < tab.rows() && tab.item(f).sel) {
            Some(row) => {
                self.reveal(row);
                let (x, y) = if self.set.thumbs {
                    let tile = self.tile_rect(row);
                    (tile.x + tile.w / 2.0, tile.y + tile.h / 2.0)
                } else {
                    (l.x + 44.0, l.y + LIST_TOP + (row + 1) as f32 * ROW_H - self.tab().scroll)
                };
                let at = self.win.to_screen(crate::ui::pt(x, y.clamp(l.y, l.bottom())));
                self.row_menu(row, at, false, cx);
            }
            None => {
                let at = self.win.to_screen(crate::ui::pt(l.x + 24.0, l.y + 24.0));
                self.background_menu(at, cx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plume_ui::lang::{ALL, Lang};

    /// An archive never silently lacks some of the selected items: those of several folders are not compressed at all.
    #[test]
    fn an_archive_holds_the_whole_selection_or_is_not_made() {
        let p = |s: &str| PathBuf::from(s);
        assert_eq!(
            App::archive_plan(&[p(r"C:\No-such-folder\One\a.txt"), p(r"C:\No-such-folder\one\b.txt")], "zip"),
            Some((p(r"C:\No-such-folder\One"), vec!["a.txt".into(), "b.txt".into()], "One.zip".into()))
        );
        assert_eq!(App::archive_plan(&[p(r"C:\No-such-folder\One\a.txt"), p(r"C:\No-such-folder\Two\a.txt")], "zip"), None);
    }

    #[test]
    fn the_address_that_is_copied() {
        let dir = PathBuf::from(r"C:\Users\sasha");
        assert_eq!(address_of(&Location::Path(dir.clone()), false).as_deref(), Some(r"C:\Users\sasha"));
        let found = |from: Option<PathBuf>| Location::Search { query: "a".into(), from };
        assert_eq!(address_of(&found(Some(dir.clone())), false).as_deref(), Some(r"C:\Users\sasha"));
        assert_eq!((address_of(&found(Some(dir)), true), address_of(&found(None), false), address_of(&Location::ThisPc, false)), (None, None, None));
        // pasted in the address bar, that of a server opens the same place
        let server = Location::parse_remote("sftp://sasha@nas:2222/srv/www").unwrap();
        let copied = address_of(&server, false).unwrap();
        assert_eq!((copied.as_str(), Location::parse_remote(&copied)), ("sftp://sasha@nas:2222/srv/www", Some(server)));
    }

    #[test]
    fn every_language_in_the_menu() {
        for (k, (l, code, _)) in ALL.iter().enumerate() {
            let id = cmd::LANG_FIRST + k as u32;
            // its line gives its code, kept in the settings, and the code gives back the line and the language
            assert_eq!(lang_of(id), Some(*code));
            assert_eq!(lang_index(code), Some(k));
            assert_eq!(Lang::parse(code), Some(*l));
        }
        assert_eq!(lang_of(cmd::LANG_FIRST + ALL.len() as u32), None);
        assert_eq!(lang_of(cmd::LANG_AUTO), None);
        for other in ["auto", "system", "", "xx"] {
            assert_eq!(lang_index(other), None, "{other}");
        }
        assert_eq!(lang_index("FR"), Some(1));
    }
}
