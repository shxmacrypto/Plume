//! English and French. The interface is written in English; `tr` gives the French when Plume Launcher speaks
//! French (its own choice, otherwise the Plume Suite's or Windows').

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
    fr(en)
}

fn fr(en: &'static str) -> &'static str {
    match en {
        "Add Ctrl, Alt or Win to the key" => "Ajoutez Ctrl, Alt ou Win à la touche",
        "Another app already uses this shortcut: choose another one" => "Une autre application utilise déjà ce raccourci : choisissez-en un autre",
        "App" => "Application",
        "Apps" => "Applications",
        "Calculator" => "Calculatrice",
        "Clear" => "Effacer",
        "Copy" => "Copier",
        "Dark" => "Sombre",
        "Desktop, Documents, Downloads, Pictures, Music, Videos, OneDrive" => "Bureau, Documents, Téléchargements, Images, Musique, Vidéos, OneDrive",
        "File index" => "Index des fichiers",
        "File" => "Fichier",
        "Files and folders" => "Fichiers et dossiers",
        "Folder" => "Dossier",
        "General" => "Général",
        "History" => "Historique",
        "Indexing files…" => "Indexation des fichiers…",
        "Indexing your folders…" => "Indexation de vos dossiers…",
        "Language" => "Langue",
        "Light" => "Clair",
        "Nothing found" => "Aucun résultat",
        "Open Plume Launcher" => "Ouvrir Plume Launcher",
        "Open" => "Ouvrir",
        "Opens the search box from anywhere" => "Ouvre la recherche depuis n'importe où",
        "Plume Launcher settings" => "Réglages de Plume Launcher",
        "Press keys…" => "Appuyez…",
        "Press the new shortcut, or Esc to cancel" => "Appuyez sur le nouveau raccourci, ou Échap pour annuler",
        "Quit" => "Quitter",
        "Rebuild" => "Reconstruire",
        "Recent" => "Récents",
        "Runs in the background, with an icon near the clock" => "Tourne en arrière-plan, avec une icône près de l'horloge",
        "Search apps, files, settings…" => "Rechercher applications, fichiers, paramètres…",
        "Search engine" => "Moteur de recherche",
        "Search in" => "Rechercher dans",
        "Search the web for \u{201c}{q}\u{201d}" => "Rechercher \u{ab}\u{a0}{q}\u{a0}\u{bb} sur le web",
        "Search" => "Rechercher",
        "Setting" => "Paramètre",
        "Settings" => "Réglages",
        "Shortcut" => "Raccourci",
        "Start menu and Store apps" => "Menu Démarrer et applications du Store",
        "Start with Windows" => "Lancer avec Windows",
        "Sums, percentages and units, like 15% of 80 or 5 km in mi" => "Calculs, pourcentages et unités, comme 15% de 80 ou 5 km en mi",
        "System" => "Système",
        "Theme" => "Thème",
        "Type to search apps, files and settings, or to calculate" => "Tapez pour chercher applications, fichiers et paramètres, ou pour calculer",
        "Web search" => "Recherche web",
        "Web" => "Web",
        "When nothing else matches, search the web" => "Quand rien d'autre ne correspond, chercher sur le web",
        "Windows settings" => "Paramètres Windows",
        "What the search box looks in, and how it opens" => "Ce que la recherche parcourt, et comment elle s'ouvre",
        "updated just now" => "mis à jour à l'instant",
        "updated {n} h ago" => "mis à jour il y a {n} h",
        "updated {n} min ago" => "mis à jour il y a {n} min",
        "{n} items" => "{n} éléments",
        "{n} results remembered, to put your picks first" => "{n} résultats retenus, pour mettre vos choix en premier",
        "Actions" => "Actions",
        "Best match" => "Meilleur résultat",
        "Open its folder" => "Ouvrir son dossier",
        "Run as administrator" => "Exécuter en tant qu'administrateur",
        "Open with…" => "Ouvrir avec…",
        "Copy its path" => "Copier son chemin",
        "Copy the whole calculation" => "Copier le calcul entier",
        "Remove from recent items" => "Retirer des éléments récents",
        "Cancel" => "Annuler",
        "Close the window" => "Fermer la fenêtre",
        "Command" => "Commande",
        "Commands" => "Commandes",
        "Empty the Recycle Bin" => "Vider la corbeille",
        "Enter brings the window forward" => "Entrée met la fenêtre devant",
        "Hibernate" => "Mettre en veille prolongée",
        "It is no longer there" => "Il n'est plus là",
        "Lock" => "Verrouiller",
        "Lock, sleep, restart, empty the Recycle Bin…" => "Verrouiller, mettre en veille, redémarrer, vider la corbeille…",
        "Not copied: another program is using the clipboard" => "Pas copié : une autre application utilise le presse-papiers",
        "Off: their names are not read nor kept" => "Désactivé : leurs noms ne sont ni lus ni gardés",
        "Open windows" => "Fenêtres ouvertes",
        "Restart" => "Redémarrer",
        "Restart now" => "Redémarrer maintenant",
        "Run" => "Lancer",
        "Shut down" => "Éteindre",
        "Shut down now" => "Éteindre maintenant",
        "Sign out" => "Se déconnecter",
        "Sign out now" => "Se déconnecter maintenant",
        "Sleep" => "Mettre en veille",
        "Switch to it" => "Aller à la fenêtre",
        "These keys write “{c}” on your keyboard: try others." => "Ces touches écrivent « {c} » sur votre clavier : essayez-en d'autres.",
        "This key cannot be used: try another one." => "Cette touche ne peut pas servir : essayez-en une autre.",
        "This window is closed" => "Cette fenêtre est fermée",
        "Turn off the screen" => "Éteindre l'écran",
        "Window" => "Fenêtre",
        "Windows refused" => "Windows a refusé",
        "Search with {name}" => "Rechercher avec {name}",
        "Open {q}" => "Ouvrir {q}",
        "Pin to the top" => "Épingler en haut",
        "Pinned" => "Épinglés",
        "Unpin" => "Désépingler",
        "Add" => "Ajouter",
        "Address, with {q} where the words go" => "Adresse, avec {q} à la place des mots",
        "Change" => "Modifier",
        "Choose another short name: one word, not used yet" => "Choisissez un autre nom court : un seul mot, pas encore utilisé",
        "Give it a short name" => "Lui donner un nom court",
        "Remove" => "Retirer",
        "Remove its short name" => "Retirer son nom court",
        "Save" => "Enregistrer",
        "Short name" => "Nom court",
        "Short name of {name}" => "Nom court de {name}",
        "Web shortcuts" => "Raccourcis web",
        "“yt cats” searches YouTube for cats" => "« yt chats » cherche « chats » sur YouTube",
        _ => en,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holes() {
        assert_eq!(fill("{a} of {b}", &["3", "10"]), "3 of 10");
        assert_eq!(fill("no holes", &["x"]), "no holes");
    }

    #[test]
    fn every_string_is_translated() {
        // the English strings of the interface, as written in the code
        let sources = [
            include_str!("ui.rs"),
            include_str!("settings_ui.rs"),
            include_str!("main.rs"),
            include_str!("actions.rs"),
            include_str!("typed.rs"),
            include_str!("commands.rs"),
        ];
        let mut missing = vec![];
        for src in sources {
            let mut rest = src;
            while let Some(i) = rest.find("tr(\"") {
                rest = &rest[i + 4..];
                let Some(end) = rest.find("\")") else { break };
                let raw = &rest[..end];
                // the one string written with escapes
                let s = raw.replace("\\u{201c}", "\u{201c}").replace("\\u{201d}", "\u{201d}");
                let s: &'static str = Box::leak(s.into_boxed_str());
                if fr(s) == s && !matches!(s, "Web" | "Actions") {
                    missing.push(s.to_string());
                }
            }
        }
        assert!(missing.is_empty(), "not translated: {missing:?}");
    }
}
