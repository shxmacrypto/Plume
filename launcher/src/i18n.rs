// Les textes de l'installeur et sa langue. L'anglais et le français sont écrits ici ; les autres langues viennent de
// tools/i18n/<code>/setup.json, par le fichier généré `i18n_more.rs` (tools/i18n/generate.py), et un texte sans
// traduction s'affiche en anglais. La langue se choisit comme dans les applis (crates/plume-ui/src/lang.rs, dont
// quelques lignes sont reprises ici : l'installeur ne dépend pas de plume-ui, pour rester petit).

use std::path::Path;

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Fr,
    Es,
    De,
    It,
    Pt,
    Nl,
    Pl,
    Tr,
    Ja,
    Zh,
}

/// Toutes les langues et leur code.
const ALL: [(Lang, &str); 11] = [
    (Lang::En, "en"),
    (Lang::Fr, "fr"),
    (Lang::Es, "es"),
    (Lang::De, "de"),
    (Lang::It, "it"),
    (Lang::Pt, "pt"),
    (Lang::Nl, "nl"),
    (Lang::Pl, "pl"),
    (Lang::Tr, "tr"),
    (Lang::Ja, "ja"),
    (Lang::Zh, "zh"),
];

impl Lang {
    /// « fr », « pt-BR »… None : pas une langue de Plume (« system », vide…).
    pub fn parse(code: &str) -> Option<Lang> {
        let c = code.trim().to_ascii_lowercase();
        let c = c.split(['-', '_']).next().unwrap_or("");
        ALL.iter().find(|l| l.1 == c).map(|l| l.0)
    }

    /// La langue d'un identifiant de langue de Windows ; l'anglais si Plume ne la parle pas.
    pub fn of_windows_id(id: u16) -> Lang {
        // le chinois de Plume est le simplifié : Chine et Singapour seulement
        if matches!(id, 0x0804 | 0x1004) {
            return Lang::Zh;
        }
        match id & 0x3ff {
            0x0c => Lang::Fr,
            0x0a => Lang::Es,
            0x07 => Lang::De,
            0x10 => Lang::It,
            0x16 => Lang::Pt,
            0x13 => Lang::Nl,
            0x15 => Lang::Pl,
            0x1f => Lang::Tr,
            0x11 => Lang::Ja,
            _ => Lang::En,
        }
    }

    /// La langue choisie pour Plume (Plume Suite, sinon le navigateur), sinon celle de Windows, sinon l'anglais.
    pub fn system() -> Lang {
        let forced = std::env::var("PLUME_SUITE_LANG").ok();
        let base = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from).unwrap_or_default().join("Plume");
        let read = |p: &Path| std::fs::read_to_string(p).ok();
        let files = [read(&base.join(r"Suite\settings.json")), read(&base.join("plume.json"))];
        pick(forced.as_deref(), &files, || unsafe { GetUserDefaultUILanguage() })
    }
}

/// Le choix lui-même : `forced` (PLUME_SUITE_LANG, essais), puis la langue écrite dans le premier fichier de réglages
/// qui en a une, puis celle de Windows (lue seulement s'il le faut).
fn pick(forced: Option<&str>, files: &[Option<String>], windows: impl FnOnce() -> u16) -> Lang {
    forced.and_then(Lang::parse).or_else(|| files.iter().flatten().find_map(|cfg| chosen_in(cfg))).unwrap_or_else(|| Lang::of_windows_id(windows()))
}

/// La langue écrite dans un fichier de réglages de Plume : `"lang":"es"` (avec ou sans espaces).
fn chosen_in(cfg: &str) -> Option<Lang> {
    let at = cfg.find("\"lang\"")?;
    let rest = cfg[at + 6..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    Lang::parse(&rest[..rest.find('"')?])
}

/// Les textes que l'installeur peut montrer. `{app}`, `{apps}`, `{error}`, `{version}`, `{installed}` sont remplacés au moment de les montrer.
/// (tools/i18n/extract.py lit les valeurs EN et FR ci-dessous : une chaîne par champ, pas de commentaire dedans.)
pub struct Strings {
    /// Une application à retirer tourne encore.
    pub close_app: &'static str,
    /// Paramètres › Applications › Plume Suite › Désinstaller.
    pub uninstall_ask: &'static str,
    /// La désinstallation de toute la suite bute sur une application ouverte.
    pub close_then_uninstall: &'static str,
    pub uninstalled: &'static str,
    pub install_failed: &'static str,
    /// La raison d'un échec : un fichier encore ouvert.
    pub file_in_use: &'static str,
    /// La raison d'un échec : l'installeur téléchargé est abîmé.
    pub damaged: &'static str,
    /// Installée alors que des applications étaient ouvertes.
    pub installed: &'static str,
    /// Plume Notepad est gardé : le Bloc-notes de Windows est encore remplacé par lui (Windows a refusé l'autorisation
    /// d'administrateur pour l'arrêter).
    pub notepad_still_on: &'static str,
    /// Plume Notepad removed, Windows Notepad still replaced by its protected copy (no administrator's permission).
    pub notepad_protected: &'static str,
    /// The reason of a failure: no room left on the disk.
    pub disk_full: &'static str,
    /// Another installer is writing.
    pub already_running: &'static str,
    /// The button that does nothing.
    pub cancel: &'static str,
    /// This installer is older than what is installed.
    pub older_title: &'static str,
    pub older: &'static str,
    pub older_yes: &'static str,
    /// This very version is installed: the installer repairs it.
    pub same_title: &'static str,
    pub same: &'static str,
    pub repair: &'static str,
    pub open_suite: &'static str,
    pub repaired: &'static str,
    pub repaired_none: &'static str,
    /// Apps are open while the installer has a new version of them.
    pub open_title: &'static str,
    pub open: &'static str,
    pub close_them: &'static str,
    pub leave_open: &'static str,
    /// They were asked to close and did not.
    pub still_open_title: &'static str,
    pub still_open: &'static str,
    pub try_again: &'static str,
    /// Apps are open while they are being removed.
    pub uninstall_open_title: &'static str,
    pub uninstall_open: &'static str,
    /// The suite is installed, but some apps could not be written.
    pub partly: &'static str,
    pub boost_title: &'static str,
    pub boost_text: &'static str,
    pub boost_anyway: &'static str,
}

#[rustfmt::skip]
pub static EN: Strings = Strings {
    close_app: "Close {app}, then try again.",
    uninstall_ask: "Uninstall Plume Suite and its apps?\n\nYour data (favorites, passwords, mail, settings) stays on this PC.",
    close_then_uninstall: "Close {app}, then uninstall again.",
    uninstalled: "Plume Suite has been uninstalled.",
    install_failed: "Plume Suite could not be installed:\n{error}",
    file_in_use: "A Plume file is still in use. Close the Plume apps, then try again.",
    damaged: "This installer is damaged. Download it again.",
    installed: "Plume Suite {version} is installed.\n\nOpen apps will use the new version the next time you start them.",
    notepad_protected: "Plume Notepad has been removed, but Windows Notepad is still replaced by Plume Notepad: Windows did not give the administrator's permission to switch it off. A protected copy of Plume Notepad keeps Notepad working.\n\nTo give Notepad back to Windows: install Plume Notepad again from Plume Suite, turn off \"Open Plume Notepad instead of Windows Notepad\" in its settings and accept Windows' prompt.",
    notepad_still_on: "Windows Notepad is still replaced by Plume Notepad: Windows did not give the administrator's permission to switch it off. Plume Notepad stays installed, so that Notepad keeps working.\n\nTo give Notepad back to Windows: open Plume Notepad, turn off \"Open Plume Notepad instead of Windows Notepad\" in its settings and accept Windows' prompt. Then remove Plume Notepad again.",
    disk_full: "There is not enough free space on this disk.",
    already_running: "Plume is already being installed or updated. Wait until that is finished, then try again.",
    cancel: "Cancel",
    older_title: "A newer version is already installed",
    older: "This PC has Plume Suite {installed}; this installer has the older version {version}.\n\nThe older version may not read what the newer one saved.",
    older_yes: "Install the older version",
    same_title: "Plume Suite {version} is already installed",
    same: "Repair checks the program of each of your apps and puts back those that are damaged or missing. Your data does not change.",
    repair: "Repair",
    open_suite: "Open Plume Suite",
    repaired: "Repaired: {apps}.",
    repaired_none: "Everything is in order: no program was damaged or missing.",
    open_title: "Close these apps to update them now?",
    open: "Open now: {apps}.\n\nAn app with unsaved work asks you first. Those left open keep working, and use the new version the next time you start them.",
    close_them: "Close these apps",
    leave_open: "Leave them open",
    still_open_title: "Some apps are still open",
    still_open: "Still open: {apps}.\n\nLook at their windows: they may be asking you something, such as saving your work.",
    try_again: "Try again",
    uninstall_open_title: "Close these apps to uninstall them?",
    uninstall_open: "Open now: {apps}.\n\nAn app with unsaved work asks you first.",
    partly: "Plume Suite is installed, but these apps keep the version they had: {apps}.\n\n{error}",
    boost_title: "Some Windows settings are still changed",
    boost_text: "Plume Boost could not put back everything it had changed in Windows. It may need the administrator's permission: accept Windows' prompt.\n\nIf you remove it anyway, these settings stay as they are. To put them back later, install Plume Boost again.",
    boost_anyway: "Remove it anyway",
};

#[rustfmt::skip]
pub static FR: Strings = Strings {
    close_app: "Fermez {app}, puis réessayez.",
    uninstall_ask: "Désinstaller Plume Suite et ses applications ?\n\nVos données (favoris, mots de passe, courrier, réglages) restent sur ce PC.",
    close_then_uninstall: "Fermez {app}, puis relancez la désinstallation.",
    uninstalled: "Plume Suite a été désinstallée.",
    install_failed: "Impossible d'installer Plume Suite :\n{error}",
    file_in_use: "Un fichier de Plume est encore utilisé. Fermez les applications Plume, puis réessayez.",
    damaged: "Ce programme d'installation est abîmé. Téléchargez-le à nouveau.",
    installed: "Plume Suite {version} est installée.\n\nLes applications ouvertes prendront la nouvelle version à leur prochain lancement.",
    notepad_protected: "Plume Notepad a été retiré, mais le Bloc-notes de Windows est toujours remplacé par Plume Notepad : Windows n'a pas donné l'autorisation d'administrateur pour l'arrêter. Une copie protégée de Plume Notepad fait marcher le Bloc-notes.\n\nPour rendre le Bloc-notes à Windows : réinstallez Plume Notepad depuis Plume Suite, désactivez « Ouvrir Plume Notepad à la place du Bloc-notes » dans ses réglages et acceptez la demande de Windows.",
    notepad_still_on: "Le Bloc-notes de Windows est toujours remplacé par Plume Notepad : Windows n'a pas donné l'autorisation d'administrateur pour l'arrêter. Plume Notepad reste installé, pour que le Bloc-notes continue de marcher.\n\nPour rendre le Bloc-notes à Windows : ouvrez Plume Notepad, désactivez « Ouvrir Plume Notepad à la place du Bloc-notes » dans ses réglages et acceptez la demande de Windows. Puis retirez de nouveau Plume Notepad.",
    disk_full: "Il n'y a pas assez de place libre sur ce disque.",
    already_running: "Plume est déjà en cours d'installation ou de mise à jour. Attendez la fin, puis réessayez.",
    cancel: "Annuler",
    older_title: "Une version plus récente est déjà installée",
    older: "Ce PC a Plume Suite {installed} ; ce programme d'installation contient la version {version}, plus ancienne.\n\nL'ancienne version pourrait ne pas lire ce que la nouvelle a enregistré.",
    older_yes: "Installer l'ancienne version",
    same_title: "Plume Suite {version} est déjà installée",
    same: "Réparer vérifie le programme de chacune de vos applications et remet ceux qui sont abîmés ou manquants. Vos données ne changent pas.",
    repair: "Réparer",
    open_suite: "Ouvrir Plume Suite",
    repaired: "Réparé : {apps}.",
    repaired_none: "Tout est en ordre : aucun programme n'était abîmé ni manquant.",
    open_title: "Fermer ces applications pour les mettre à jour maintenant ?",
    open: "Ouvertes en ce moment : {apps}.\n\nUne application qui a du travail non enregistré vous demande d'abord. Celles qui restent ouvertes continuent de marcher et prendront la nouvelle version à leur prochain lancement.",
    close_them: "Fermer ces applications",
    leave_open: "Les laisser ouvertes",
    still_open_title: "Des applications sont encore ouvertes",
    still_open: "Encore ouvertes : {apps}.\n\nRegardez leurs fenêtres : elles vous posent peut-être une question, comme enregistrer votre travail.",
    try_again: "Réessayer",
    uninstall_open_title: "Fermer ces applications pour les désinstaller ?",
    uninstall_open: "Ouvertes en ce moment : {apps}.\n\nUne application qui a du travail non enregistré vous demande d'abord.",
    partly: "Plume Suite est installée, mais ces applications gardent la version qu'elles avaient : {apps}.\n\n{error}",
    boost_title: "Des réglages de Windows sont encore modifiés",
    boost_text: "Plume Boost n'a pas pu remettre tout ce qu'il avait changé dans Windows. Il lui faut peut-être l'autorisation d'administrateur : acceptez la demande de Windows.\n\nSi vous le retirez quand même, ces réglages restent tels quels. Pour les remettre plus tard, réinstallez Plume Boost.",
    boost_anyway: "Le retirer quand même",
};

/// Les textes dans cette langue (l'anglais pour une langue pas encore traduite ; un texte manquant d'une traduction
/// y est déjà en anglais, voir generate.py).
pub fn strings(lang: Lang) -> &'static Strings {
    match lang {
        Lang::En => &EN,
        Lang::Fr => &FR,
        other => crate::i18n_more::strings(other).unwrap_or(&EN),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_language_chosen_for_plume_comes_first() {
        let never = || -> u16 { panic!("Windows is not asked when Plume has a language") };
        let suite = Some(r#"{"theme":"dark","lang":"de"}"#.to_string());
        let web = Some("{\n  \"lang\" : \"ja\"\n}".to_string());
        // Plume Suite, then the browser, whatever Windows says
        assert_eq!(pick(None, &[suite.clone(), web.clone()], never), Lang::De);
        assert_eq!(pick(None, &[None, web.clone()], never), Lang::Ja);
        assert_eq!(pick(None, &[Some(r#"{"lang":"system"}"#.into()), web.clone()], never), Lang::Ja);
        assert_eq!(pick(None, &[Some("not json".into()), Some(r#"{"lang":"zh"}"#.into())], never), Lang::Zh);
        // PLUME_SUITE_LANG (tests) before everything; a value that is not a language is ignored
        assert_eq!(pick(Some("fr"), &[suite.clone(), web.clone()], never), Lang::Fr);
        assert_eq!(pick(Some("pt-BR"), &[], never), Lang::Pt);
        assert_eq!(pick(Some("auto"), &[suite, web], never), Lang::De);
    }

    #[test]
    fn otherwise_the_language_of_windows_otherwise_english() {
        let none = [None, Some(r#"{"lang":"system"}"#.to_string())];
        for (id, l) in [
            (0x040c, Lang::Fr),
            (0x0c0c, Lang::Fr),
            (0x0c0a, Lang::Es),
            (0x080a, Lang::Es),
            (0x0407, Lang::De),
            (0x0410, Lang::It),
            (0x0416, Lang::Pt),
            (0x0816, Lang::Pt),
            (0x0413, Lang::Nl),
            (0x0415, Lang::Pl),
            (0x041f, Lang::Tr),
            (0x0411, Lang::Ja),
            (0x0804, Lang::Zh),
            (0x1004, Lang::Zh),
            (0x0409, Lang::En),
            // traditional Chinese (Taiwan, Hong Kong), Korean: not a language of Plume
            (0x0404, Lang::En),
            (0x0c04, Lang::En),
            (0x0412, Lang::En),
        ] {
            assert_eq!(pick(None, &none, || id), l, "{id:#06x}");
        }
        assert_eq!(pick(None, &[], || 0x0411), Lang::Ja);
    }

    #[rustfmt::skip]
    fn all(s: &Strings) -> [&'static str; 35] {
        [
            s.close_app, s.uninstall_ask, s.close_then_uninstall, s.uninstalled, s.install_failed, s.file_in_use, s.damaged,
            s.installed, s.notepad_still_on, s.notepad_protected,
            s.disk_full, s.already_running, s.cancel, s.older_title, s.older, s.older_yes,
            s.same_title, s.same, s.repair, s.open_suite, s.repaired, s.repaired_none,
            s.open_title, s.open, s.close_them, s.leave_open, s.still_open_title, s.still_open,
            s.try_again, s.uninstall_open_title, s.uninstall_open, s.partly,
            s.boost_title, s.boost_text, s.boost_anyway,
        ]
    }

    #[test]
    fn every_text_has_its_english_and_its_french() {
        for (en, fr) in all(&EN).into_iter().zip(all(&FR)) {
            assert!(!en.trim().is_empty() && !fr.trim().is_empty());
            assert_ne!(en, fr, "a French text left in English");
            // the same {placeholders}
            let holes = |t: &str| t.split('{').skip(1).map(|p| p.split('}').next().unwrap().to_string()).collect::<Vec<_>>();
            assert_eq!(holes(en), holes(fr), "{en}");
        }
        assert_eq!(strings(Lang::En).uninstalled, EN.uninstalled);
        assert_eq!(strings(Lang::Fr).uninstalled, FR.uninstalled);
        // every language (a translation, or English where there is none yet): never an empty text, the same
        // {placeholders} as the English one
        let holes = |t: &str| t.split('{').skip(1).map(|p| p.split('}').next().unwrap().to_string()).collect::<Vec<_>>();
        for (l, _) in ALL {
            if l != Lang::En {
                assert_ne!(strings(l).boost_text, EN.boost_text, "{l:?}");
            }
            for (t, en) in all(strings(l)).into_iter().zip(all(&EN)) {
                assert!(!t.trim().is_empty(), "{l:?}");
                assert_eq!(holes(t), holes(en), "{l:?}: {t}");
            }
        }
    }
}
