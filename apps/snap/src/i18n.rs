//! English and French. The interface is written in English; `tr` gives the French when Plume speaks French
//! (Plume Snap's choice, otherwise the Suite's, otherwise Windows').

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

/// "1,5" rather than "1.5": French and most of Plume's other languages (not Japanese and Chinese).
pub fn decimal_comma() -> bool {
    use plume_ui::lang::Lang;
    french() || plume_ui::lang::more().is_some_and(|l| !matches!(l, Lang::Ja | Lang::Zh))
}

fn system_french() -> bool {
    // (the same choice as the rest of Plume: Plume Suite's setting decides, "Windows' language" included; Plume
    // Web's only when Plume Suite has none)
    plume_ui::lang::Lang::system() == plume_ui::lang::Lang::Fr
}

/// `{}` holes filled in order.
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
    fr(en).unwrap_or(en)
}

/// The French of a text of the app; None: not in the table (`tools/i18n` reads its English and French from here).
fn fr(en: &str) -> Option<&'static str> {
    Some(match en {
        "Pen" => "Crayon",
        "Line" => "Ligne",
        "Arrow" => "Flèche",
        "Box" => "Rectangle",
        "Filled box" => "Rectangle plein",
        "Ellipse" => "Ellipse",
        "Highlighter" => "Surligneur",
        "Text" => "Texte",
        "Numbered step" => "Étape numérotée",
        "Blur" => "Flou",
        "Pixelate" => "Pixeliser",
        "Copy" => "Copier",
        "Save" => "Enregistrer",
        "Share with a link" => "Partager par un lien",
        "Pin on the screen" => "Épingler à l'écran",
        "Read the text" => "Lire le texte",
        "Record this area" => "Filmer cette zone",
        "Open in Plume Create" => "Ouvrir dans Plume Create",
        "Send with Plume Drop" => "Envoyer avec Plume Drop",
        "Print" => "Imprimer",
        "Drag the picture into another app" => "Glisser l'image dans une autre application",
        "Undo" => "Annuler",
        "Redo" => "Rétablir",
        "Sound of the PC" => "Son du PC",
        "Microphone" => "Micro",
        "Show the pointer" => "Montrer le pointeur",
        "Close" => "Fermer",
        "Colour" => "Couleur",
        "Thickness" => "Épaisseur",
        "Record" => "Filmer",
        "Capture an area" => "Capturer une zone",
        "Capture a window" => "Capturer une fenêtre",
        "Capture the whole screen" => "Capturer tout l'écran",
        "Stop the recording" => "Arrêter l'enregistrement",
        "Record the screen" => "Filmer l'écran",
        "Pick a colour" => "Prélever une couleur",
        "Read text" => "Lire du texte",
        "History" => "Historique",
        "Settings" => "Réglages",
        "Quit" => "Quitter",
        "This window does not allow captures." => "Cette fenêtre n'autorise pas les captures.",
        "Hold the button and drag it to the other app." => "Gardez le bouton enfoncé et glissez jusqu'à l'autre application.",
        "Size of the area: {}" => "Taille de la zone : {}",
        "Click to copy the colour   ·   Arrows: one pixel   ·   Esc: close" => "Cliquez pour copier la couleur   ·   Flèches : un pixel   ·   Échap : fermer",
        "Click a window to choose it   ·   Esc: close" => "Cliquez sur une fenêtre pour la choisir   ·   Échap : fermer",
        "Drag over the text to read it   ·   Esc: close" => "Glissez sur le texte pour le lire   ·   Échap : fermer",
        "Drag to choose an area   ·   Click to take a window   ·   Ctrl+A: whole screen   ·   Esc: close" => {
            "Glissez pour choisir une zone   ·   Cliquez pour prendre une fenêtre   ·   Ctrl+A : tout l'écran   ·   Échap : fermer"
        }
        "Recording" => "Enregistrement",
        "Finishing…" => "Finalisation…",
        "Resume" => "Reprendre",
        "Pause" => "Pause",
        "Stop and save" => "Arrêter et enregistrer",
        "Click again to throw it away" => "Cliquez encore pour tout jeter",
        "Throw away" => "Jeter",
        "Click to cancel" => "Cliquez pour annuler",
        "Drag it into another app" => "Glissez-la dans une autre application",
        "Copied" => "Copié",
        "Done" => "Fait",
        "Your changes are not saved. Close again to leave without them." => "Vos modifications ne sont pas enregistrées. Fermez encore pour partir sans elles.",
        "Update the capture" => "Mettre à jour la capture",
        "This file cannot be opened" => "Ce fichier ne s'ouvre pas",
        "{} copied" => "{} copié",
        "Capture updated" => "Capture mise à jour",
        "Windows gave no picture of the screen" => "Windows n'a donné aucune image de l'écran",
        "This happens on a locked or protected screen. Try again once it is back." => {
            "Cela arrive sur un écran verrouillé ou protégé. Réessayez une fois l'écran revenu."
        }
        "The picture could not be made" => "L'image n'a pas pu être créée",
        "Not enough memory. Try a smaller area." => "Pas assez de mémoire. Essayez une zone plus petite.",
        "Not copied" => "Rien n'a été copié",
        "Another app is holding the clipboard. Try again." => "Une autre application occupe le presse-papiers. Réessayez.",
        "Not saved" => "Rien n'a été enregistré",
        "Check that the folder of the settings exists and that the disk is not full." => {
            "Vérifiez que le dossier choisi dans les réglages existe et que le disque n'est pas plein."
        }
        "The app could not be opened" => "L'application n'a pas pu s'ouvrir",
        "Not printed" => "Rien n'a été imprimé",
        "The printer refused the picture." => "L'imprimante a refusé l'image.",
        "A recording was saved" => "Un enregistrement a été sauvé",
        "The PC or Plume Snap had stopped before the end. Videos saved: {}." => "Le PC ou Plume Snap s'était arrêté avant la fin. Vidéos sauvées : {}.",
        "Show in folder" => "Voir dans le dossier",
        "Ready: Plume Snap waits near the clock" => "C'est prêt : Plume Snap attend près de l'horloge",
        "Its key works as long as it is there. Start it with Windows, so that it always answers?" => {
            "Son raccourci marche tant qu'il est là. Le lancer avec Windows, pour qu'il réponde toujours ?"
        }
        "Not now" => "Pas maintenant",
        "Start with Windows" => "Lancer avec Windows",
        "Save the capture" => "Enregistrer la capture",
        "Draw on it" => "Dessiner dessus",
        "Delete" => "Supprimer",
        "Saved" => "Enregistré",
        "No text was found in this area." => "Aucun texte trouvé dans cette zone.",
        "Text copied" => "Texte copié",
        "See the text" => "Voir le texte",
        "Windows cannot read text yet" => "Windows ne sait pas encore lire le texte",
        "No language with text recognition is installed on this PC. In the Windows settings, add a language with its “Optical character recognition” option, then try again." => {
            "Aucune langue avec la reconnaissance de texte n'est installée sur ce PC. Dans les paramètres de Windows, ajoutez une langue avec son option « Reconnaissance optique de caractères », puis réessayez."
        }
        "Open the Windows settings" => "Ouvrir les paramètres de Windows",
        "The text could not be read" => "Le texte n'a pas pu être lu",
        "Try a larger area, or a capture where the text is bigger." => "Essayez une zone plus grande, ou une capture où le texte est plus gros.",
        "This edition of Windows has no video encoder. Install the “Media Feature Pack” from the optional features of Windows." => {
            "Cette édition de Windows n'a pas d'encodeur vidéo. Installez le « Pack de fonctionnalités multimédias » depuis les fonctionnalités facultatives de Windows."
        }
        "Windows gave no picture of this window or screen." => "Windows n'a donné aucune image de cette fenêtre ou de cet écran.",
        "The sound of the PC could not be recorded. Try without it." => "Le son du PC n'a pas pu être enregistré. Essayez sans lui.",
        "No microphone answered. Check that one is plugged in and that Windows lets desktop apps use it." => {
            "Aucun micro n'a répondu. Vérifiez qu'il est branché et que Windows laisse les applications de bureau l'utiliser."
        }
        "The disk is almost full." => "Le disque est presque plein.",
        "The window was closed." => "La fenêtre a été fermée.",
        "The video could not be written to the disk." => "La vidéo n'a pas pu être écrite sur le disque.",
        "Make a GIF" => "Faire un GIF",
        "Share" => "Partager",
        "Watch" => "Regarder",
        "The recording was cut for a moment and went on by itself. It is in {} files." => {
            "L’enregistrement a été coupé un instant et a repris tout seul. Il est en {} fichiers."
        }
        "What was recorded before is saved." => "Ce qui a été filmé avant est enregistré.",
        "Recording saved" => "Vidéo enregistrée",
        "Nothing was recorded" => "Rien n'a été filmé",
        "This file is sent to Plume's server, which gives you a link to paste anywhere. Anyone who has the link can see it." => {
            "Ce fichier part sur le serveur de Plume, qui vous donne un lien à coller où vous voulez. Toute personne qui a le lien peut le voir."
        }
        "It is erased after 7 days, and you can erase it before, from the history. No capture leaves this PC unless you press Share." => {
            "Il est effacé au bout de 7 jours, et vous pouvez l'effacer avant, depuis l'historique. Aucune capture ne quitte ce PC si vous n'appuyez pas sur Partager."
        }
        "Cancel" => "Annuler",
        "Share it" => "Partager",
        "Making it lighter, then sending…" => "Allègement, puis envoi…",
        "Sending…" => "Envoi…",
        "Link copied, available for {} days" => "Lien copié, disponible {} jours",
        "Link ready, available for {} days" => "Lien prêt, disponible {} jours",
        "Erase it" => "L'effacer",
        "Open" => "Ouvrir",
        "Send a lighter version" => "Envoyer une version plus légère",
        "Too large to share" => "Trop lourd pour être partagé",
        "This file takes {}, and a link takes at most {}." => "Ce fichier pèse {}, et un lien accepte au plus {}.",
        "Not shared" => "Rien n'a été partagé",
        "The link no longer works: the file is erased from the server." => "Le lien ne marche plus : le fichier est effacé du serveur.",
        "Not erased" => "Le lien n'a pas été effacé",
        "Saved in “{}”" => "Enregistré dans « {} »",
        "The capture is kept in the history." => "La capture est gardée dans l'historique.",
        "This file is no longer there" => "Ce fichier n'est plus là",
        "The key of this link is not readable on this PC. The file goes by itself after 7 days." => {
            "La clé de ce lien n'est pas lisible sur ce PC. Le fichier partira de lui-même au bout de 7 jours."
        }
        "Print Screen is held by another app" => "Impr. écran est pris par une autre application",
        "Close that app or free the key in its settings. Meanwhile the other shortcut works." => {
            "Fermez cette application ou libérez la touche dans ses réglages. En attendant, l'autre raccourci marche."
        }
        "Plume Snap will be there at the next start." => "Plume Snap sera là au prochain démarrage.",
        "Windows refused the change." => "Windows a refusé le changement.",
        "This capture is shared" => "Cette capture est partagée",
        "Erase its link first: once it is out of the history, only the 7 days would end it." => {
            "Effacez d'abord son lien : une fois hors de l'historique, seuls les 7 jours y mettraient fin."
        }
        "Erase the link" => "Effacer le lien",
        "Not deleted" => "Rien n'a été supprimé",
        "The file is in use, or its folder refuses it." => "Le fichier est utilisé, ou son dossier le refuse.",
        "In the Recycle Bin" => "Dans la Corbeille",
        "Save as…" => "Enregistrer sous…",
        "Copy the link" => "Copier le lien",
        "Erase the link now" => "Effacer le lien maintenant",
        "Plume's server does not answer. Check your connection and try again." => "Le serveur de Plume ne répond pas. Vérifiez votre connexion et réessayez.",
        "Many files were sent in a short time. Try again in a little while." => {
            "Beaucoup de fichiers ont été envoyés en peu de temps. Réessayez dans un petit moment."
        }
        "The server has no more room for now. Try again tomorrow." => "Le serveur n'a plus de place pour l'instant. Réessayez demain.",
        "Sharing is stopped for now on Plume's server." => "Le partage est arrêté pour l'instant sur le serveur de Plume.",
        "This link was already erased." => "Ce lien était déjà effacé.",
        "The server does not take this kind of file." => "Le serveur n'accepte pas ce type de fichier.",
        "The file cannot be read any more." => "Le fichier n'est plus lisible.",
        "The server answered something unexpected. Try again later." => "Le serveur a donné une réponse inattendue. Réessayez plus tard.",
        "Which key should capture the screen?" => "Quelle touche doit capturer l'écran ?",
        "Print Screen is the quickest: one key, the screen freezes, you choose an area. Windows 11 may open its own capture tool with that key. If you agree, Plume Snap turns that Windows setting off, and puts it back if you change your mind or uninstall Plume Snap." => {
            "Impr. écran est la plus rapide : une touche, l'écran se fige, vous choisissez une zone. Windows 11 peut ouvrir son propre outil de capture avec cette touche. Si vous êtes d'accord, Plume Snap désactive ce réglage de Windows, et le remet si vous changez d'avis ou désinstallez Plume Snap."
        }
        "Otherwise Plume Snap answers to {}, and Print Screen stays as it is. You can change this in the settings." => {
            "Sinon Plume Snap répond à {}, et Impr. écran reste comme elle est. Vous pourrez changer cela dans les réglages."
        }
        "Use {}" => "Utiliser {}",
        "Use Print Screen" => "Utiliser Impr. écran",
        "Print Screen" => "Impr. écran",
        "Search a title, an app, a date" => "Chercher un titre, une application, une date",
        "Where to save the captures" => "Où enregistrer les captures",
        "Capture" => "Capturer",
        "No shortcut: choose one in the settings." => "Aucun raccourci : choisissez-en un dans les réglages.",
        "Another app uses it: choose other keys in the settings." => "Une autre application l'utilise : choisissez d'autres touches dans les réglages.",
        "Freezes the screen, from any app." => "Fige l'écran, depuis n'importe quelle application.",
        "At once" => "Tout de suite",
        "Delay" => "Délai",
        "The screen freezes: choose, draw on it, and it is copied or saved." => "L'écran se fige : choisissez, dessinez dessus, et c'est copié ou enregistré.",
        "Area" => "Zone",
        "Drag, then adjust and draw" => "Glissez, puis ajustez et dessinez",
        "Window" => "Fenêtre",
        "Click the one you want" => "Cliquez sur celle que vous voulez",
        "Whole screen" => "Écran entier",
        "The one with the pointer" => "Celui où est le pointeur",
        "All screens" => "Tous les écrans",
        "In one picture" => "Dans une seule image",
        "Same area again" => "La même zone",
        "Exactly where it was" => "Exactement là où elle était",
        "More than a picture" => "Plus qu'une image",
        "A video of an area, a window or a screen" => "La vidéo d'une zone, d'une fenêtre ou d'un écran",
        "Copies the words of an area" => "Copie les mots d'une zone",
        "Copies the colour of a pixel" => "Copie la couleur d'un pixel",
        "Recent" => "Récentes",
        "Open the folder" => "Ouvrir le dossier",
        "Search" => "Rechercher",
        "Clear the search" => "Effacer la recherche",
        "{} found" => "{} trouvées",
        "On this PC only." => "Sur ce PC seulement.",
        "Captures: {}   ·   Not saved elsewhere: {}" => "Captures : {}   ·   Pas enregistrées ailleurs : {}",
        "No capture yet" => "Pas encore de capture",
        "What you capture is kept here, so that you find it again even when you forgot to save it." => {
            "Ce que vous capturez est gardé ici, pour le retrouver même si vous avez oublié de l'enregistrer."
        }
        "Nothing found" => "Rien trouvé",
        "Try a word of the window's title, the name of an app, or a month." => "Essayez un mot du titre de la fenêtre, le nom d'une application ou un mois.",
        "1 day left" => "Encore 1 jour",
        "{} days left" => "Encore {} jours",
        "More" => "Plus",
        "Video" => "Vidéo",
        "Pinned capture" => "Capture épinglée",
        "Opacity {} %" => "Opacité {} %",
        "Actual size" => "Taille réelle",
        "Text of the capture" => "Texte de la capture",
        "{} characters" => "{} caractères",
        "Copy all" => "Tout copier",
        "System" => "Système",
        "No capture leaves this PC unless you press Share." => "Aucune capture ne quitte ce PC si vous n'appuyez pas sur Partager.",
        "No capture leaves this PC." => "Aucune capture ne quitte ce PC.",
        "Shortcuts" => "Raccourcis",
        "Instead of the capture tool of Windows, which gets its key back when you turn this off." => {
            "À la place de l'outil de capture de Windows, qui retrouve sa touche quand vous désactivez ceci."
        }
        "Another app holds the key: close it, then turn this off and on again." => {
            "Une autre application tient la touche : fermez-la, puis désactivez et réactivez ceci."
        }
        "Capture with Print Screen" => "Capturer avec Impr. écran",
        "The other choices are one click away on the frozen screen." => "Les autres choix sont à un clic sur l'écran figé.",
        "The same keys stop the recording." => "Les mêmes touches arrêtent l'enregistrement.",
        "Press the new keys…" => "Appuyez sur les nouvelles touches…",
        "None" => "Aucun",
        "Another app uses it: try other keys." => "Une autre application l'utilise : essayez d'autres touches.",
        "Remove this shortcut" => "Retirer ce raccourci",
        "Captures" => "Captures",
        "Change…" => "Changer…",
        "Where they are saved" => "Où elles sont enregistrées",
        "Format" => "Format",
        "PNG keeps every pixel, JPEG is lighter." => "Le PNG garde chaque pixel, le JPEG est plus léger.",
        "Copying also saves" => "Copier enregistre aussi",
        "In the folder above. Otherwise it is only in the history." => "Dans le dossier ci-dessus. Sinon, elle est seulement dans l'historique.",
        "Saving also copies" => "Enregistrer copie aussi",
        "Say when a capture is saved" => "Dire quand une capture est enregistrée",
        "A small notice, for four seconds." => "Un petit message, pendant quatre secondes.",
        "Small preview after a capture" => "Petit aperçu après une capture",
        "To drag it out, pin it or draw on it again." => "Pour la glisser ailleurs, l'épingler ou la redessiner.",
        "Until closed" => "Jusqu'à sa fermeture",
        "The preview stays" => "L'aperçu reste",
        "The pointer in the picture" => "Le pointeur dans l'image",
        "Videos" => "Vidéos",
        "Images per second" => "Images par seconde",
        "Low" => "Basse",
        "Normal" => "Normale",
        "High" => "Haute",
        "Quality" => "Qualité",
        "The higher it is, the larger the file." => "Plus elle est haute, plus le fichier est lourd.",
        "The pointer in the video" => "Le pointeur dans la vidéo",
        "What you hear while it records." => "Ce que vous entendez pendant l'enregistrement.",
        "No limit" => "Sans limite",
        "Beyond that the oldest go. Those you saved are never touched." => {
            "Au-delà, les plus anciennes partent. Celles que vous avez enregistrées ne sont jamais touchées."
        }
        "Captures you did not save" => "Captures non enregistrées",
        "Sharing" => "Partage",
        "A file goes to Plume's server only when you press Share, and is erased after 7 days." => {
            "Un fichier ne part sur le serveur de Plume que si vous appuyez sur Partager, et il est effacé au bout de 7 jours."
        }
        "The Share button" => "Le bouton Partager",
        "General" => "Général",
        "In the background: it only waits for its shortcut." => "En arrière-plan : il attend seulement son raccourci.",
        "Colours are copied as" => "Les couleurs sont copiées en",
        "Theme" => "Thème",
        "Dark" => "Sombre",
        "Light" => "Clair",
        "Language" => "Langue",
        "Red" => "Rouge",
        "Orange" => "Orange",
        "Yellow" => "Jaune",
        "Green" => "Vert",
        "Light blue" => "Bleu clair",
        "Blue" => "Bleu",
        "Purple" => "Violet",
        "Pink" => "Rose",
        "Black" => "Noir",
        "White" => "Blanc",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holes() {
        assert_eq!(fill("{} of {}", &["1", "2"]), "1 of 2");
        assert_eq!(fill("{}", &["{}"]), "{}");
        assert_eq!(fill("nothing", &["1"]), "nothing");
    }

    /// Every text given to `tr` in the code has its French.
    #[test]
    fn all_translated() {
        let mut stack = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
        let (mut missing, mut seen) = (vec![], 0);
        while let Some(d) = stack.pop() {
            for p in std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()) {
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                if p.ends_with("i18n.rs") || p.ends_with("i18n_more.rs") || p.extension().is_none_or(|e| e != "rs") {
                    continue;
                }
                let src = std::fs::read_to_string(&p).unwrap();
                for (i, _) in src.match_indices("tr(") {
                    // (not the end of another name: push_str)
                    if src[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                        continue;
                    }
                    let part = &src[i + 3..];
                    let Some(part) = part.trim_start().strip_prefix('"') else { continue };
                    let Some(end) = part.find('"') else { continue };
                    seen += 1;
                    if fr(&part[..end]).is_none() {
                        missing.push(format!("{}: {}", p.display(), &part[..end]));
                    }
                }
            }
        }
        assert!(seen > 200, "{seen}");
        assert!(missing.is_empty(), "{missing:#?}");
    }
}
