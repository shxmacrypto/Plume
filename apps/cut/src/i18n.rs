//! English and French. The interface is written in English; `tr` gives the French when Plume speaks French
//! (Plume's choice, otherwise Windows').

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
    if french() { french_of(en).unwrap_or(en) } else { en }
}

/// A message made elsewhere (in English), translated when it is known (in every language, like `tr`).
pub fn tr_dyn(s: &str) -> &str {
    if let Some(t) = crate::i18n_more::tr(s) {
        return t;
    }
    if french() { french_of(s).unwrap_or(s) } else { s }
}

fn french_of(en: &str) -> Option<&'static str> {
    Some(match en {
        "Where is {a} now?" => "Où est {a} maintenant ?",
        "This file is not of the same kind: a video replaces a video, a picture a picture, a sound a sound." => {
            "Ce fichier n'est pas du même genre : une vidéo remplace une vidéo, une image une image, un son un son."
        }
        "Every file of this project is there again" => "Tous les fichiers de ce projet sont de nouveau là",
        "Could not read the captions: {a}" => "Lecture des sous-titres impossible : {a}",
        "There are no captions in this file" => "Il n'y a pas de sous-titres dans ce fichier",
        "Captions added: {}" => "Sous-titres ajoutés : {}",
        "Import captions (.srt)" => "Importer des sous-titres (.srt)",
        "There is no text on the timeline" => "Il n'y a pas de texte sur la timeline",
        "Save the texts as captions (.srt)" => "Enregistrer les textes comme sous-titres (.srt)",
        "voice" => "voix",
        "No microphone answers. Look at Windows' Settings, Privacy, Microphone." => {
            "Aucun micro ne répond. Regardez dans les Réglages de Windows : Confidentialité, Microphone."
        }
        "The recording stopped: the microphone no longer answers, or the disk is full." => {
            "L'enregistrement s'est arrêté : le micro ne répond plus, ou le disque est plein."
        }
        "Open…" => "Ouvrir…",
        "Export the texts as captions (.srt)" => "Exporter les textes en sous-titres (.srt)",
        "Find…" => "Trouver…",
        "Add as music at the playhead" => "Ajouter comme musique à la tête de lecture",
        "Save this frame as a picture" => "Enregistrer cette image de la vidéo",
        "Picture saved: {}" => "Image enregistrée : {}",
        "Cut out the silences" => "Retirer les silences",
        "No silence long enough to cut out" => "Aucun silence assez long à retirer",
        "Silences cut out: {} ({} shorter)" => "Silences retirés : {} ({} de moins)",
        "Remove from the project" => "Retirer du projet",
        "Remove with its clips ({})" => "Retirer avec ses clips ({})",
        "Captions made elsewhere (.srt) come in as texts; those of the timeline can be saved the same way." => {
            "Des sous-titres faits ailleurs (.srt) arrivent comme des textes ; ceux de la timeline s'enregistrent de la même façon."
        }
        "A video is being exported" => "Une vidéo est en cours d'exportation",
        "Closing now stops it: the video would not be made." => "Fermer maintenant l'arrête : la vidéo ne serait pas faite.",
        "Stop and close" => "Arrêter et fermer",
        "Keep exporting" => "Continuer l'exportation",
        "Record a voice (again: stop)" => "Enregistrer une voix (encore : arrêter)",
        "Movement" => "Mouvement",
        "Still" => "Fixe",
        "Closer" => "Plus près",
        "Farther" => "Plus loin",
        "Left" => "Gauche",
        "Right" => "Droite",
        "Up" => "Haut",
        "Down" => "Bas",
        "The view moves slowly over the photo while it is shown." => "La vue se déplace lentement sur la photo pendant qu'elle est montrée.",
        "Stop recording" => "Arrêter l'enregistrement",
        "Record a voice at the playhead" => "Enregistrer une voix à la tête de lecture",
        "Windows cannot read this picture (its codec may be missing)" => "Windows ne sait pas lire cette image (son codec manque peut-être)",
        "Project" => "Projet",
        "Cannot create the project" => "Impossible de créer le projet",
        "{} file(s) of this project cannot be found" => "{} fichier(s) de ce projet sont introuvables",
        "Cannot open the project" => "Impossible d'ouvrir le projet",
        "Open a project" => "Ouvrir un projet",
        "Nothing to split under the playhead" => "Rien à couper sous la tête de lecture",
        "Gap closed" => "Espace refermé",
        "Select the clip a transition leads into" => "Sélectionnez le clip où mène la transition",
        "Plume Cut needs FFmpeg to read videos: install it first" => "Plume Cut a besoin de FFmpeg pour lire les vidéos : installez-le d'abord",
        "Import media" => "Importer des médias",
        "Nothing to play" => "Rien à lire",
        "The timeline is empty" => "La timeline est vide",
        "None found: the processor encodes" => "Aucune trouvée : le processeur encode",
        "Looking…" => "Recherche…",
        "Saved" => "Enregistré",
        "Could not save: {a}" => "Enregistrement impossible : {a}",
        "Save the changes?" => "Enregistrer les modifications ?",
        "{a} has changes that are not saved yet." => "{a} contient des modifications pas encore enregistrées.",
        "Don't save" => "Ne pas enregistrer",
        "Save project as…" => "Enregistrer le projet sous…",
        "Your text" => "Votre texte",
        "Snapping on" => "Magnétisme activé",
        "Snapping off" => "Magnétisme désactivé",
        "Title" => "Titre",
        "Subtitle" => "Sous-titre",
        "Caption on a box" => "Légende sur un fond",
        "Your caption" => "Votre légende",
        "Big and bold" => "Grand et gras",
        "WOW" => "WOW",
        "Main" => "Vidéo",
        "Overlay" => "Calque",
        "Text" => "Texte",
        "Sound" => "Son",
        "Music" => "Musique",
        "Export" => "Exporter",
        "Cut, arrange and export your videos, on this PC." => "Coupez, assemblez et exportez vos vidéos, sur ce PC.",
        "New project" => "Nouveau projet",
        "Open project" => "Ouvrir un projet",
        "Recent projects" => "Projets récents",
        "No projects yet" => "Aucun projet pour l'instant",
        "Start a new one, or drop videos on this window." => "Créez-en un, ou déposez des vidéos sur cette fenêtre.",
        "Plume Cut reads and exports videos with FFmpeg (about 100 MB, downloaded once)." => {
            "Plume Cut lit et exporte les vidéos avec FFmpeg (environ 100 Mo, téléchargé une fois)."
        }
        "Downloading FFmpeg… {}%" => "Téléchargement de FFmpeg… {} %",
        "FFmpeg could not be installed" => "FFmpeg n'a pas pu être installé",
        "FFmpeg is on its way: another Plume app is downloading it." => "FFmpeg arrive : une autre application Plume le télécharge.",
        "The downloaded file is not the expected one, so nothing was installed" => "Le fichier téléchargé n'est pas celui attendu : rien n'a été installé",
        "Install FFmpeg" => "Installer FFmpeg",
        "Media" => "Médias",
        "Transitions" => "Transitions",
        "No media yet" => "Aucun média pour l'instant",
        "Import videos, pictures and music, or drop them here." => "Importez des vidéos, des photos et de la musique, ou déposez-les ici.",
        "Import" => "Importer",
        "Reading {} file(s)…" => "Lecture de {} fichier(s)…",
        "missing" => "introuvable",
        "Click to add a text at the playhead." => "Cliquez pour ajouter un texte à la tête de lecture.",
        "Select a clip that follows another, then pick how it begins." => "Sélectionnez un clip qui en suit un autre, puis choisissez comment il commence.",
        "Cut" => "Cut",
        "Crossfade" => "Fondu enchaîné",
        "Dip to black" => "Passage au noir",
        "Add clips to the timeline to see them here" => "Ajoutez des clips à la timeline pour les voir ici",
        "Exporting…" => "Exportation…",
        "about {} left" => "encore {} environ",
        "Cancel" => "Annuler",
        "Your video is ready" => "Votre vidéo est prête",
        "Done" => "Terminé",
        "Show in folder" => "Afficher dans le dossier",
        "The export failed" => "L'exportation a échoué",
        "Resolution" => "Résolution",
        "Format" => "Format",
        "Video codec" => "Codec vidéo",
        "H.264 (everywhere)" => "H.264 (partout)",
        "Use the graphics card" => "Utiliser la carte graphique",
        "Change" => "Changer",
        "Keyboard shortcuts" => "Raccourcis clavier",
        "Play / pause" => "Lecture / pause",
        "Backwards, stop, forwards (again: faster)" => "Arrière, stop, avant (encore : plus vite)",
        "One frame (Shift: one second)" => "Une image (Maj : une seconde)",
        "Previous / next cut" => "Coupe précédente / suivante",
        "Start / end" => "Début / fin",
        "Split at the playhead" => "Couper à la tête de lecture",
        "Delete the selected clips" => "Supprimer les clips sélectionnés",
        "Delete and close the gap" => "Supprimer et refermer l'espace",
        "Select several clips" => "Sélectionner plusieurs clips",
        "Select everything" => "Tout sélectionner",
        "Undo" => "Annuler",
        "Redo" => "Rétablir",
        "Add a text" => "Ajouter un texte",
        "Snapping on or off" => "Magnétisme activé ou non",
        "Zoom the timeline" => "Zoomer la timeline",
        "Show the whole timeline" => "Voir toute la timeline",
        "Zoom around the mouse" => "Zoomer autour de la souris",
        "Save now (saving is automatic)" => "Enregistrer (l'enregistrement est automatique)",
        "New project / open a project" => "Nouveau projet / ouvrir un projet",
        "Clear the selection, close a dialog" => "Désélectionner, fermer une fenêtre",
        "Close" => "Fermer",
        "Settings" => "Réglages",
        "Appearance" => "Apparence",
        "Like Windows" => "Comme Windows",
        "Dark" => "Sombre",
        "Light" => "Clair",
        "Language" => "Langue",
        "Export with the graphics card" => "Exporter avec la carte graphique",
        "FFmpeg is not installed yet" => "FFmpeg n'est pas encore installé",
        "Exports go to" => "Les exports vont dans",
        "just now" => "à l'instant",
        "{} min ago" => "il y a {} min",
        "{} h ago" => "il y a {} h",
        "{} days ago" => "il y a {} jours",
        "Size" => "Taille",
        "Left / right" => "Gauche / droite",
        "Up / down" => "Haut / bas",
        "Rotation" => "Rotation",
        "Opacity" => "Opacité",
        "Crop left" => "Rogner à gauche",
        "Crop top" => "Rogner en haut",
        "Crop right" => "Rogner à droite",
        "Crop bottom" => "Rogner en bas",
        "Volume" => "Volume",
        "Fade in" => "Fondu d'entrée",
        "Fade out" => "Fondu de sortie",
        "Speed" => "Vitesse",
        "Brightness" => "Luminosité",
        "Contrast" => "Contraste",
        "Saturation" => "Saturation",
        "Box opacity" => "Opacité du fond",
        "Animation length" => "Durée de l'animation",
        "Transition length" => "Durée de la transition",
        "Picture" => "Image",
        "Colour" => "Couleur",
        "Style" => "Style",
        "Motion" => "Animation",
        "{} clips selected" => "{} clips sélectionnés",
        "Drag them together on the timeline, or delete them." => "Déplacez-les ensemble sur la timeline, ou supprimez-les.",
        "Delete" => "Supprimer",
        "Delete and close the gaps" => "Supprimer et refermer les espaces",
        "Fit" => "Ajuster",
        "Fill" => "Remplir",
        "Reset" => "Réinitialiser",
        "Crop" => "Rogner",
        "Lower the music under voices" => "Baisser la musique sous les voix",
        "While other sounds play, the music gets quieter by itself." => "Pendant que d'autres sons jouent, la musique baisse d'elle-même.",
        "The clip keeps the same moment of the video: faster makes it shorter." => "Le clip garde le même moment de la vidéo : plus vite le rend plus court.",
        "Font" => "Police",
        "Bold" => "Gras",
        "Box behind the text" => "Fond derrière le texte",
        "Position" => "Position",
        "Centre" => "Centrer",
        "None" => "Aucune",
        "Fade" => "Fondu",
        "Rise" => "Montée",
        "Slide" => "Glissement",
        "Coming in" => "À l'entrée",
        "Going out" => "À la sortie",
        "Transition in" => "Transition d'entrée",
        "Place this clip right after another one to add a transition." => "Placez ce clip juste après un autre pour ajouter une transition.",
        "{} clips" => "{} clips",
        "Name" => "Nom",
        "Frame" => "Cadre",
        "Frames per second" => "Images par seconde",
        "Select a clip on the timeline to change it. Projects save by themselves." => {
            "Sélectionnez un clip sur la timeline pour le modifier. Les projets s'enregistrent tout seuls."
        }
        "Drag media here, or click + on a clip of the bin" => "Glissez des médias ici, ou cliquez sur + d'un média de la bibliothèque",
        "Save exports in" => "Enregistrer les exports dans",
        "No room there" => "Pas de place ici",
        "The main track cannot be removed" => "La piste principale ne peut pas être supprimée",
        "There is only one main track" => "Il n'y a qu'une piste principale",
        "Add a track" => "Ajouter une piste",
        "Video track" => "Piste vidéo",
        "Text track" => "Piste de texte",
        "Sound track" => "Piste son",
        "Remove this track" => "Supprimer cette piste",
        "Remove this track?" => "Supprimer cette piste ?",
        "Clips on this track: {}. They go with it; Undo brings them back." => "Clips sur cette piste : {}. Ils partent avec elle ; Annuler les fait revenir.",
        "Remove" => "Supprimer",
        "Add to the timeline" => "Ajouter à la timeline",
        "One frame back" => "Une image en arrière",
        "One frame on" => "Une image en avant",
        "Cut out" => "Couper",
        "Copy" => "Copier",
        "Paste" => "Coller",
        "Duplicate" => "Dupliquer",
        "Copy, cut the selected clips" => "Copier, couper les clips sélectionnés",
        "Paste at the playhead" => "Coller à la tête de lecture",
        "About {a}" => "Environ {a}",
        "About {a}, made in about {b}" => "Environ {a}, prêt en {b} environ",
        "Sound on" => "Remettre le son",
        "Sound off" => "Couper le son",
        "Show the pictures" => "Afficher les images",
        "Hide the pictures" => "Masquer les images",
        "Unknown media" => "Média inconnu",
        "Unknown track" => "Piste inconnue",
        "That track does not take this kind of file" => "Cette piste ne prend pas ce type de fichier",
        "No track for it" => "Aucune piste pour lui",
        "That is not a sound file" => "Ce n'est pas un fichier son",
        "That track does not take this kind of clip" => "Cette piste ne prend pas ce type de clip",
        "A transition needs a clip right before this one" => "Une transition a besoin d'un clip juste avant celui-ci",
        "Graphics card encoder failed: using the processor" => "L'encodeur de la carte graphique a échoué : le processeur prend le relais",
        "No picture or sound in this file" => "Ni image ni son dans ce fichier",
        "The length of this file is unknown" => "La durée de ce fichier est inconnue",
        "Not a video, picture or sound" => "Ce n'est pas une vidéo, une image ou un son",
        _ => return None,
    })
}

/// The tests that change the language (a setting of the whole process) or read a text through it, one at a time.
#[cfg(test)]
pub static LANG: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    /// K: a message made elsewhere (the export's notes) is shown in the language in use, not only in French.
    #[test]
    fn messages_from_elsewhere_are_translated() {
        let _one = LANG.lock().unwrap_or_else(|e| e.into_inner());
        let note = "Graphics card encoder failed: using the processor";
        set("de");
        let (de, want) = (tr_dyn(note), crate::i18n_more::tr(note));
        set("fr");
        let fr = tr_dyn(note);
        set("en");
        let en = tr_dyn(note);
        assert_eq!(fr, "L'encodeur de la carte graphique a échoué : le processeur prend le relais");
        assert_eq!(Some(de), want);
        assert_ne!(de, note, "shown in English in German");
        assert_eq!(en, note);
    }

    #[test]
    fn every_text_has_its_french() {
        let mut missing = Vec::new();
        for src in [
            include_str!("ui/mod.rs"),
            include_str!("ui/panels.rs"),
            include_str!("ui/props.rs"),
            include_str!("ui/timeline.rs"),
            include_str!("model.rs"),
            include_str!("export.rs"),
        ] {
            let mut rest = src;
            while let Some(i) = rest.find("tr(\"") {
                let word = i > 0 && (rest.as_bytes()[i - 1].is_ascii_alphanumeric() || rest.as_bytes()[i - 1] == b'_');
                rest = &rest[i + 4..];
                if word {
                    continue;
                }
                let end = rest.find("\")").unwrap_or(0);
                let s = rest[..end].replace("\\\"", "\"");
                if french_of(&s).is_none() {
                    missing.push(s);
                }
            }
        }
        // the refusals of the model and the notes of the export reach the screen through tr / tr_dyn
        for s in [
            crate::model::NO_ROOM,
            crate::tools::BAD_DOWNLOAD,
            "Graphics card encoder failed: using the processor",
            "Unknown media",
            "Unknown track",
            "That track does not take this kind of file",
            "No track for it",
            "That is not a sound file",
            "That track does not take this kind of clip",
            "A transition needs a clip right before this one",
            crate::model::MAIN_STAYS,
            crate::model::ONE_MAIN,
            crate::ui::OTHER_KIND,
            // what FFmpeg's reading of a file can refuse (shown when an import fails)
            "No picture or sound in this file",
            "The length of this file is unknown",
            "Not a video, picture or sound",
            "Windows cannot read this picture (its codec may be missing)",
        ] {
            if french_of(s).is_none() {
                missing.push(s.to_string());
            }
        }
        assert!(missing.is_empty(), "no French for {missing:?}");
        assert_eq!(fill("{} of {}", &["1", "2"]), "1 of 2");
    }
}
