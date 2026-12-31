//! The texts Plume Web writes from Rust (dialogs, the focus page, the reader bar, import and update errors…).
//! English is the key given to `tr`, French is the table below; the other languages are translations
//! (tools/i18n/<code>/web-native.json, turned into the generated `i18n_more.rs`). A text with no translation shows
//! in English. The page's own texts are elsewhere: the `TXT` tables of src/ui.
//!
//! The language is the browser's Language setting; "auto" is the one chosen for Plume in Plume Suite, otherwise
//! Windows' (the same order as the native apps: `plume_ui::lang`).

use plume_ui::lang::{self, Lang};

/// From now on the texts follow `setting`: "en", "fr", "ja"… or "auto" (anything else means "auto").
pub fn set(setting: &str) {
    lang::choose(setting);
}

/// The Language setting written in the browser's plume.json (`{"cfg": {"lang": …}}`), "auto" when there is none.
pub fn setting_in(plume_json: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(plume_json.trim_start_matches('\u{feff}')).unwrap_or_default();
    v["cfg"]["lang"].as_str().unwrap_or("auto").to_string()
}

/// Before the browser's window exists (uninstall, registration): the setting read from plume.json.
pub fn set_from_file(path: &std::path::Path) {
    set(&setting_in(&std::fs::read_to_string(path).unwrap_or_default()));
}

/// The code of the language in use ("en", "fr", "zh"…).
pub fn code() -> &'static str {
    lang::current().code()
}

/// `en` in the language in use.
pub fn tr(en: &'static str) -> &'static str {
    if let Some(t) = crate::i18n_more::tr(en) {
        return t;
    }
    if lang::current() != Lang::Fr {
        return en;
    }
    french(en).unwrap_or(en)
}

/// `tr`, then each `{name}` replaced by its value.
pub fn trf(en: &'static str, values: &[(&str, &str)]) -> String {
    let mut s = tr(en).to_string();
    for (k, v) in values {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

#[rustfmt::skip]
fn french(en: &str) -> Option<&'static str> {
    Some(match en {
        // uninstall (setup.rs)
        "Uninstall Plume Web?\n\nYour favorites, history and passwords are kept unless you choose to delete them in the next step." => "Désinstaller Plume Web ?\n\nVos favoris, votre historique et vos mots de passe sont conservés, sauf si vous choisissez de les supprimer à l'étape suivante.",
        "Close Plume, then uninstall it again." => "Fermez Plume, puis relancez la désinstallation.",
        "Also delete Plume Web's data (favorites, history, its saved passwords, website sign-ins, extensions, settings)?\n\nThe other Plume apps keep their data. This can't be undone." => "Supprimer aussi les données de Plume Web (favoris, historique, ses mots de passe enregistrés, connexions aux sites, extensions, réglages) ?\n\nLes autres applications Plume gardent leurs données. C'est définitif.",
        "Plume Web has been uninstalled." => "Plume Web a été désinstallé.",
        // default browser (defbrowser.rs): Windows shows them in Default apps and in Explorer
        "Light browser for Windows" => "Navigateur léger pour Windows",
        "Plume HTML Document" => "Document HTML Plume",
        // closing during a download, "Save as" (main.rs)
        "A download is in progress. It will stop if you close Plume.\n\nClose Plume anyway?" => "Un téléchargement est en cours. Il s'arrêtera si vous fermez Plume.\n\nFermer Plume quand même ?",
        "{n} downloads are in progress. They will stop if you close Plume.\n\nClose Plume anyway?" => "{n} téléchargements sont en cours. Ils s'arrêteront si vous fermez Plume.\n\nFermer Plume quand même ?",
        "All files" => "Tous les fichiers",
        "Images" => "Images",
        // updates (shown in "The update failed: …")
        "Plume is already up to date" => "Plume est déjà à jour",
        "this release has no installer" => "cette version n'a pas d'installeur",
        // starting, the engine, the data file (engine.rs, main.rs)
        "Plume Web needs Microsoft Edge WebView2 to show web pages, and it is missing on this PC. Install “WebView2 Runtime” from Microsoft's website, then try again." => "Plume Web a besoin de Microsoft Edge WebView2 pour afficher les pages web, et il manque sur ce PC. Installez « WebView2 Runtime » depuis le site de Microsoft, puis réessayez.",
        "Plume Web could not start the engine that shows web pages (Microsoft Edge WebView2). Your tabs and favorites are safe.\n\nWindows may be updating it, or another program may be using Plume Web's data. If this happens again, restart the PC." => "Plume Web n'a pas pu démarrer le moteur qui affiche les pages web (Microsoft Edge WebView2). Vos onglets et vos favoris sont intacts.\n\nWindows est peut-être en train de le mettre à jour, ou un autre programme utilise les données de Plume Web. Si cela se reproduit, redémarrez le PC.",
        "The engine that shows web pages (Microsoft Edge WebView2) keeps stopping. Your tabs and favorites are safe.\n\nTry again, or close Plume Web?" => "Le moteur qui affiche les pages web (Microsoft Edge WebView2) s'arrête sans cesse. Vos onglets et vos favoris sont intacts.\n\nRéessayer, ou fermer Plume Web ?",
        "Plume Web can't read its data file (plume.json): another program is using it.\n\nTry again, or continue without your tabs, favorites and settings? They stay in the file, and nothing you change this time will be kept." => "Plume Web ne peut pas lire son fichier de données (plume.json) : un autre programme l'utilise.\n\nRéessayer, ou continuer sans vos onglets, vos favoris et vos réglages ? Ils restent dans le fichier, et rien de ce que vous changerez cette fois ne sera gardé.",
        // a file of favorites (bookfile.rs)
        "There are no favorites in this file" => "Il n'y a aucun favori dans ce fichier",
        // passwords, sessions
        "Plume: fill in your password on {site}" => "Plume : remplir votre mot de passe sur {site}",
        "A password vault already exists: unlock it with its master password." => "Un coffre à mots de passe existe déjà : déverrouillez-le avec son mot de passe maître.",
        // the read-only address line of popup windows (main.rs)
        "Not secure" => "Non sécurisé",
        // context menu of a page, on selected text (search.rs)
        "Search for “{q}”" => "Rechercher « {q} »",
        "Copy clean link" => "Copier le lien nettoyé",
        "Paste and go" => "Coller et y aller",
        "Last session" => "Dernière session",
        // focus: the page shown instead of a blocked site (tools07.rs)
        "Stay focused" => "On reste concentré",
        "{site} is paused during your focus session." => "{site} est en pause pendant votre session de focus.",
        "5 more minutes" => "5 minutes de plus",
        "Go back" => "Revenir en arrière",
        "Come back in {time}" => "Reviens dans {time}",
        // in web pages (page.js): ruler, color picker, reader
        "Drag to measure · Esc to exit" => "Glissez pour mesurer · Échap pour quitter",
        "Click a color · Esc to cancel" => "Cliquez sur une couleur · Échap pour annuler",
        "Smaller text" => "Texte plus petit",
        "Larger text" => "Texte plus grand",
        "Theme" => "Thème",
        "Listen" => "Écouter",
        "Close reader" => "Fermer le mode lecture",
        // importing from another browser (import.rs, sqlite.rs)
        "{browser}: {error}" => "{browser} : {error}",
        "Can't read the favorites" => "Favoris illisibles",
        "History is locked (close the browser)" => "Historique verrouillé (fermez le navigateur)",
        "Firefox history is locked (close Firefox)" => "Historique de Firefox verrouillé (fermez Firefox)",
        "Can't read the database" => "Base illisible",
        "Can't read the data" => "Données illisibles",
        "winsqlite3.dll is missing" => "winsqlite3.dll introuvable",
        // extensions, video tools
        "The extension has no manifest.json" => "L'extension n'a pas de manifest.json",
        "Not an extension file (is the extension still available?)" => "Pas un fichier d'extension (l'extension est-elle encore disponible ?)",
        "The engine refused this extension. {error}" => "Le moteur a refusé cette extension. {error}",
        "The extension file is incomplete" => "Le fichier de l'extension est incomplet",
        "ffmpeg.exe is not in the download" => "ffmpeg.exe ne se trouve pas dans le téléchargement",
        "The downloaded file is not the expected one, so nothing was installed" => "Le fichier téléchargé n'est pas celui attendu : rien n'a été installé",
        "yt-dlp could not be checked, so nothing was installed. Try again later." => {
            "yt-dlp n'a pas pu être vérifié : rien n'a été installé. Réessayez plus tard."
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every `tr("…")` / `trf("…"` of the Rust files, as written in the source.
    fn used() -> Vec<String> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut out = vec![];
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.extension().is_none_or(|x| x != "rs") || p.file_name().is_some_and(|n| n == "i18n.rs" || n == "i18n_more.rs") {
                continue;
            }
            let src = std::fs::read_to_string(&p).unwrap();
            for call in ["tr(\"", "trf(\""] {
                for (at, _) in src.match_indices(call) {
                    // `i18n::tr("` or `tr("` alone (not `attr("`…)
                    if src[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                        continue;
                    }
                    let rest = &src[at + call.len()..];
                    let mut lit = String::new();
                    let mut chars = rest.chars();
                    while let Some(c) = chars.next() {
                        match c {
                            '"' => break,
                            '\\' => match chars.next() {
                                Some('n') => lit.push('\n'),
                                Some(o) => lit.push(o),
                                None => {}
                            },
                            c => lit.push(c),
                        }
                    }
                    out.push(lit);
                }
            }
        }
        out
    }

    #[test]
    fn every_text_has_english_and_french() {
        let used = used();
        assert!(used.len() >= 30, "the texts are found: {}", used.len());
        for en in &used {
            let fr = french(en).unwrap_or_else(|| panic!("no French for {en:?}"));
            assert!(!fr.trim().is_empty() && !en.trim().is_empty(), "{en:?}");
            let holes = |s: &str| {
                let mut h: Vec<String> = s.split('{').skip(1).filter_map(|x| x.split_once('}').map(|y| y.0.to_string())).collect();
                h.sort();
                h
            };
            assert_eq!(holes(en), holes(fr), "same {{placeholders}} in French: {en:?}");
        }
    }

    // one test for everything that changes the language: tests run side by side and the language is shared
    #[test]
    fn the_language_setting() {
        assert_eq!(setting_in(r#"{"cfg":{"theme":"dark","lang":"ja"},"rl":[{"lang":"de"}]}"#), "ja");
        assert_eq!(setting_in("\u{feff}{\"cfg\":{\"lang\":\"fr\"}}"), "fr");
        assert_eq!(setting_in(r#"{"cfg":{}}"#), "auto");
        assert_eq!(setting_in("not json"), "auto");

        for (l, c, _) in lang::ALL {
            set(c);
            assert_eq!((lang::current(), code()), (l, c));
        }
        set("fr");
        assert_eq!(tr("Stay focused"), "On reste concentré");
        assert_eq!(trf("Come back in {time}", &[("time", "5 min")]), "Reviens dans 5 min");
        set("en");
        assert_eq!(tr("Stay focused"), "Stay focused");
        assert_eq!(trf("{site} is paused during your focus session.", &[("site", "x.com")]), "x.com is paused during your focus session.");
        // a text with no translation shows in English, in every language
        for (_, c, _) in lang::ALL {
            set(c);
            assert_eq!(tr("not a text of Plume"), "not a text of Plume");
            if c != "fr" {
                assert_eq!(crate::i18n_more::tr("not a text of Plume"), None);
            }
        }
        // "auto" (or anything that is not a language) is not a language: `choose` then takes the language chosen for
        // Plume, otherwise Windows' (Lang::system, tested in plume-ui; not called here: it reads the real profile)
        for auto in ["auto", "", "system", "xx"] {
            assert_eq!(Lang::parse(auto), None);
        }
        set("en");
    }
}
