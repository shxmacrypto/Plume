//! English and French. The interface is written in English; `tr` gives the French when Plume speaks French
//! (Plume Notepad's setting, else Plume's, else Windows').

use std::sync::atomic::{AtomicBool, Ordering};

static FR: AtomicBool = AtomicBool::new(false);

pub fn set(lang: &str) {
    let fr = match lang {
        "fr" => true,
        "en" => false,
        _ => system_french(),
    };
    // the other languages (plume-ui `lang`, the generated `i18n_more`): French then steps aside
    plume_ui::lang::choose(lang);
    FR.store(fr && plume_ui::lang::more().is_none(), Ordering::Relaxed);
}

pub fn french() -> bool {
    FR.load(Ordering::Relaxed)
}

fn system_french() -> bool {
    // (the same choice as the rest of Plume: Plume Suite's setting decides, "Windows' language" included; Plume
    // Web's only when Plume Suite has none)
    plume_ui::lang::Lang::system() == plume_ui::lang::Lang::Fr
}

/// `{n}`-style holes filled in order.
pub fn fill(s: &str, args: &[&str]) -> String {
    let mut out = String::new();
    let mut rest = s;
    let mut i = 0;
    while let Some(a) = rest.find('{') {
        let Some(b) = rest[a..].find('}') else { break };
        out.push_str(&rest[..a]);
        out.push_str(args.get(i).copied().unwrap_or(""));
        i += 1;
        rest = &rest[a + b + 1..];
    }
    out.push_str(rest);
    out
}

pub fn tr(en: &'static str) -> &'static str {
    if let Some(t) = crate::i18n_more::tr(en) {
        return t;
    }
    if !french() {
        return en;
    }
    french_of(en).unwrap_or(en)
}

fn french_of(en: &str) -> Option<&'static str> {
    Some(match en {
        "(empty pad)" => "(pad vide)",
        "1 pad" => "1 pad",
        "1 replacement" => "1 remplacement",
        "Recent files" => "Fichiers récents",
        "No recent files" => "Aucun fichier récent",
        "Reopen the closed tab" => "Rouvrir l'onglet fermé",
        "Clear this list" => "Vider cette liste",
        "Previous result" => "Résultat précédent",
        "Next result" => "Résultat suivant",
        "Match case" => "Respecter la casse",
        "Whole word" => "Mot entier",
        "Regular expression" => "Expression régulière",
        "Encoding" => "Encodage",
        "Line endings" => "Fins de ligne",
        "1 word" => "1 mot",
        "{n} words" => "{n} mots",
        "Keep on top" => "Garder au-dessus",
        "Color" => "Couleur",
        "All files" => "Tous les fichiers",
        "Another program changed {name} after you opened it. Save mine: your text replaces the file. Reload: the file's text comes back here, and yours moves to a new tab." => {
            "Un autre programme a modifié {name} après son ouverture. Garder le mien : votre texte remplace le fichier. Recharger : le texte du fichier revient ici, et le vôtre passe dans un nouvel onglet."
        }
        "Reload" => "Recharger",
        "Save mine" => "Garder le mien",
        "The file is gone" => "Le fichier a disparu",
        "The file was changed" => "Le fichier a été modifié",
        "Your text is kept in a new tab: {name}" => "Votre texte est gardé dans un nouvel onglet : {name}",
        "{name} was deleted or moved by another program. Save it to create it again with your text." => {
            "{name} a été supprimé ou déplacé par un autre programme. Enregistrez-le pour le recréer avec votre texte."
        }
        "Anywhere in Windows: {keys}" => "Partout dans Windows : {keys}",
        "Check spelling" => "Vérifier l'orthographe",
        "In notes, .txt and .md files, with Windows' dictionaries, on this PC." => {
            "Dans les notes et les fichiers .txt et .md, avec les dictionnaires de Windows, sur ce PC."
        }
        "No suggestion" => "Aucune suggestion",
        "Add to the dictionary" => "Ajouter au dictionnaire",
        "Ignore this word" => "Ignorer ce mot",
        "Cut" => "Couper",
        "Copy" => "Copier",
        "Paste" => "Coller",
        "Select all" => "Tout sélectionner",
        "All tabs" => "Tous les onglets",
        "Find in all open tabs" => "Rechercher dans tous les onglets ouverts",
        "No results in the open tabs" => "Aucun résultat dans les onglets ouverts",
        "Results: {n}. Tabs: {t}" => "Résultats : {n}. Onglets : {t}",
        "Replacements: {n}. Tabs: {t}" => "Remplacements : {n}. Onglets : {t}",
        "Lines" => "Lignes",
        "Duplicate" => "Dupliquer",
        "Delete the line" => "Supprimer la ligne",
        "Join the lines" => "Joindre les lignes",
        "Move up" => "Déplacer vers le haut",
        "Move down" => "Déplacer vers le bas",
        "Sort A to Z" => "Trier de A à Z",
        "Sort Z to A" => "Trier de Z à A",
        "Remove repeated lines" => "Retirer les lignes répétées",
        "Remove spaces at line ends" => "Retirer les espaces en fin de ligne",
        "UPPER CASE" => "MAJUSCULES",
        "lower case" => "minuscules",
        "Repeated lines removed: {n}" => "Lignes répétées retirées : {n}",
        "Lines cleaned: {n}" => "Lignes nettoyées : {n}",
        "The lines are already in this order" => "Les lignes sont déjà dans cet ordre",
        "Your unsaved texts couldn't be kept" => "Vos textes n'ont pas pu être gardés",
        "Your unsaved texts couldn't be kept on the disk. Is it full? Plume Notepad keeps trying." => {
            "Vos textes non enregistrés n'ont pas pu être gardés sur le disque. Est-il plein ? Plume Notepad réessaie."
        }
        "Plume Notepad couldn't write them on the disk: it may be full. Make some room or save them in files, then close again. If you close now, they are lost." => {
            "Plume Notepad n'a pas pu les écrire sur le disque : il est peut-être plein. Faites de la place ou enregistrez-les dans des fichiers, puis fermez à nouveau. Si vous fermez maintenant, ils sont perdus."
        }
        "Close anyway" => "Fermer quand même",
        "Files on a drive or a server that isn't there now: their tabs come back when it is." => {
            "Des fichiers sont sur un disque ou un serveur absent en ce moment : leurs onglets reviendront avec lui."
        }
        "Texts from another Plume Notepad window are back here" => "Les textes d'une autre fenêtre de Plume Notepad sont revenus ici",
        "Appearance" => "Apparence",
        "Cancel" => "Annuler",
        "Choose Plume Notepad for .txt in Windows Settings" => "Choisissez Plume Notepad pour .txt dans les Paramètres de Windows",
        "Choose…" => "Choisir…",
        "Couldn't change it" => "Impossible de le changer",
        "Couldn't open the file: {e}" => "Impossible d'ouvrir le fichier : {e}",
        "Couldn't save: {e}" => "Impossible d'enregistrer : {e}",
        "Couldn't print: {e}" => "Impossible d'imprimer : {e}",
        "No printer is set as the default" => "Aucune imprimante n'est définie par défaut",
        "Pages sent to the printer: {n}" => "Pages envoyées à l'imprimante : {n}",
        "Print…" => "Imprimer…",
        "Printing was stopped" => "L'impression a été arrêtée",
        "The printer {name} can't be used" => "L'imprimante {name} ne peut pas être utilisée",
        "Your list of open tabs couldn't be read. Unsaved texts were reopened." => {
            "La liste des onglets ouverts n'a pas pu être lue. Les textes non enregistrés ont été rouverts."
        }
        "Dark" => "Sombre",
        "Default app for text files" => "App par défaut des fichiers texte",
        "Delete" => "Supprimer",
        "Delete pad" => "Supprimer le pad",
        "Delete this pad?" => "Supprimer ce pad ?",
        "Don't save" => "Ne pas enregistrer",
        "Editor" => "Éditeur",
        "English" => "English",
        "Find" => "Rechercher",
        "Fixed width" => "Chasse fixe",
        "Font" => "Police",
        "For notepad.exe, the Run box and apps that open Notepad. Windows asks for an administrator's permission." => {
            "Pour notepad.exe, la boîte Exécuter et les apps qui ouvrent le Bloc-notes. Windows demande l'accord d'un administrateur."
        }
        "Windows starts Plume Notepad from a folder your account can change. Turn this on to move it to a protected folder (an administrator's permission is asked)." => {
            "Windows démarre Plume Notepad depuis un dossier que votre compte peut modifier. Activez ceci pour le placer dans un dossier protégé (l'accord d'un administrateur est demandé)."
        }
        "Français" => "Français",
        "Go" => "Aller",
        "Go to line" => "Atteindre la ligne",
        "Go to line…" => "Atteindre la ligne…",
        "Hide all pads" => "Masquer tous les pads",
        "Insert time and date" => "Insérer l'heure et la date",
        "Language" => "Langue",
        "Light" => "Clair",
        "Line number (1 to {n})" => "Numéro de ligne (1 à {n})",
        "Line numbers" => "Numéros de ligne",
        "Ln {l}, Col {c}" => "Ligne {l}, col. {c}",
        "More" => "Plus",
        "New pad" => "Nouveau pad",
        "New sticky pad" => "Nouveau pad",
        "New tab" => "Nouvel onglet",
        "No results" => "Aucun résultat",
        "Open" => "Ouvrir",
        "Open Plume Notepad" => "Ouvrir Plume Notepad",
        "Open Plume Notepad instead of Windows Notepad" => "Ouvrir Plume Notepad à la place du Bloc-notes",
        "Open in Plume Notepad" => "Ouvrir dans Plume Notepad",
        "Open my pads when I sign in" => "Ouvrir mes pads à la connexion",
        "Plume Notepad stays near the clock when its window is closed." => "Plume Notepad reste près de l'horloge quand sa fenêtre est fermée.",
        "Plume Notepad: 1 pad" => "Plume Notepad : 1 pad",
        "Plume Notepad: plain text, tabs, and sticky pads." => "Plume Notepad : texte brut, onglets et pads repositionnables.",
        "Plume Notepad: {n} pads" => "Plume Notepad : {n} pads",
        "Quit" => "Quitter",
        "Redo" => "Rétablir",
        "Reopen as {enc}" => "Rouvrir en {enc}",
        "Replace" => "Remplacer",
        "Replace all" => "Tout remplacer",
        "Replace with" => "Remplacer par",
        "Reset zoom" => "Zoom par défaut",
        "Sans serif" => "Sans empattement",
        "Save" => "Enregistrer",
        "Save all" => "Tout enregistrer",
        "Save anyway" => "Enregistrer quand même",
        "Save as" => "Enregistrer sous",
        "Save as UTF-8" => "Enregistrer en UTF-8",
        "Save as {enc}" => "Enregistrer en {enc}",
        "Save as…" => "Enregistrer sous…",
        "Save changes to {name}?" => "Enregistrer les modifications de {name} ?",
        "Saving loses them for good. Save anyway?" => "Ils seront perdus pour de bon à l'enregistrement. Enregistrer quand même ?",
        "Settings" => "Réglages",
        "Show all" => "Tout afficher",
        "Show all pads" => "Afficher tous les pads",
        "Some bytes are not valid {enc}: they show as \u{FFFD}" => "Certains octets ne sont pas du {enc} valide : ils s'affichent en \u{FFFD}",
        "Some bytes would be lost" => "Des octets seraient perdus",
        "Some characters can't be saved in ANSI" => "Certains caractères n'existent pas en ANSI",
        "Status bar" => "Barre d'état",
        "Sticky pad" => "Pad",
        "Sticky pads" => "Pads",
        "System" => "Système",
        "Text files" => "Fichiers texte",
        "The file is too big (more than 512 MB)" => "Le fichier est trop gros (plus de 512 Mo)",
        "Theme" => "Thème",
        "They would become \"?\". Save in UTF-8 instead?" => "Ils deviendraient « ? ». Enregistrer plutôt en UTF-8 ?",
        "This is a folder" => "C'est un dossier",
        "Type a line number" => "Tapez un numéro de ligne",
        "Undo" => "Annuler",
        "Untitled" => "Sans titre",
        "Untitled {n}" => "Sans titre {n}",
        "Waiting for Windows…" => "En attente de Windows…",
        "Windows Notepad" => "Bloc-notes de Windows",
        "Windows Notepad is back" => "Le Bloc-notes de Windows est de retour",
        "Windows did not allow it" => "Windows ne l'a pas permis",
        "Windows lets only you choose it: Plume Notepad is listed for .txt, .log, .ini, .md…" => {
            "Windows vous laisse seul le choisir : Plume Notepad est proposé pour .txt, .log, .ini, .md…"
        }
        "Windows now opens Plume Notepad instead of Notepad" => "Windows ouvre désormais Plume Notepad au lieu du Bloc-notes",
        "Word wrap" => "Retour à la ligne",
        "Write something…" => "Écrivez quelque chose…",
        "Your changes will be lost if you don't save them." => "Vos modifications seront perdues si vous ne les enregistrez pas.",
        "Zoom in" => "Zoom avant",
        "Zoom out" => "Zoom arrière",
        "\"{q}\" not found" => "« {q} » introuvable",
        "{i} of {n}" => "{i} sur {n}",
        "{name} will be created when you save" => "{name} sera créé à l'enregistrement",
        "{n} characters" => "{n} caractères",
        "{n} characters ({s} selected)" => "{n} caractères ({s} sélectionnés)",
        "{n} pads" => "{n} pads",
        "{n} replacements" => "{n} remplacements",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holes() {
        assert_eq!(fill("{i} of {n}", &["3", "12"]), "3 of 12");
        assert_eq!(fill("no holes", &["x"]), "no holes");
        assert!(french_of("Save").is_some());
    }
}
