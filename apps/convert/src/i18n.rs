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

/// (Tests that set the language run one at a time.)
#[cfg(test)]
pub fn test_lang() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    set("en");
    guard
}

/// "Label: text", with the space French puts before the colon.
pub fn colon(a: &str, b: &str) -> String {
    if french() { format!("{a} : {b}") } else { format!("{a}: {b}") }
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

/// A message made at run time (by the worker): its French when it is a known one. "Pass 2 of 2" is built here.
pub fn tr_known(en: &str) -> Option<&'static str> {
    // the nine other languages first, as `tr` does
    if let Some(t) = crate::i18n_more::tr(en) {
        return Some(t);
    }
    if !french() {
        return None;
    }
    french_of(en)
}

fn french_of(en: &str) -> Option<&'static str> {
    Some(match en {
        "No video, sound or picture in this folder" => "Ni vidéo, ni son, ni image dans ce dossier",
        "Too many files: the first {n} were added" => "Trop de fichiers : les {n} premiers ont été ajoutés",
        "Files are still being converted" => "Des fichiers sont encore en cours de conversion",
        "Closing now stops it: what is not finished is not made." => "Fermer maintenant arrête tout : ce qui n'est pas fini ne sera pas fait.",
        "Keep converting" => "Continuer la conversion",
        "Stop and close" => "Arrêter et fermer",
        // presets
        "For phone" => "Pour téléphone",
        "For Discord" => "Pour Discord",
        "Smaller file" => "Fichier plus léger",
        "Audio only" => "Son seul",
        "GIF" => "GIF",
        "Images" => "Images",
        "Extract frames" => "Captures",
        "Trim" => "Couper",
        "Mute" => "Sans le son",
        "Rotate" => "Pivoter",
        "Advanced" => "Avancé",
        "Plays everywhere" => "Se lit partout",
        "Under the size limit" => "Sous la limite",
        "Fewer MB" => "Moins de Mo",
        "MP3, M4A, FLAC…" => "MP3, M4A, FLAC…",
        "Video or photos" => "Vidéo ou photos",
        "WebP, JPEG, PNG…" => "WebP, JPEG, PNG…",
        "Stills from a video" => "Images d'une vidéo",
        "Keep a part" => "Garder un passage",
        "Remove the sound" => "Retirer le son",
        "Turn the picture" => "Tourner l'image",
        "Pick every setting" => "Tous les réglages",
        // preset choices
        "MP4 with H.264 and AAC, at most 1080p: plays on every phone, TV and browser." => {
            "MP4 en H.264 et AAC, 1080p au plus : se lit sur tous les téléphones, téléviseurs et navigateurs."
        }
        "Two passes find the quality that fills the size without going over." => "Deux passes trouvent la qualité qui remplit la taille sans la dépasser.",
        "Stay under" => "Rester sous",
        "H.264 at a lower quality and at most 1080p. Often a third of the size." => {
            "H.264 en qualité un peu plus basse, 1080p au plus. Souvent trois fois plus léger."
        }
        "Format" => "Format",
        "Frames per second" => "Images par seconde",
        "From a video" => "D'une vidéo",
        "From photos" => "De photos",
        "Trim the video first: GIFs grow fast." => "Coupez d'abord la vidéo : un GIF grossit vite.",
        "Each photo stays" => "Chaque photo dure",
        "Several photos" => "Plusieurs photos",
        "Plays" => "Lecture",
        "One animated GIF" => "Un GIF animé",
        "One GIF each" => "Un GIF par photo",
        "In a loop" => "En boucle",
        "Once" => "Une fois",
        "One photo makes a still GIF. Several play one after the other, in name order." => {
            "Une photo donne un GIF fixe. Plusieurs défilent l'une après l'autre, dans l'ordre des noms."
        }
        "Slideshow of {n} photos" => "Diaporama de {n} photos",
        "Quality" => "Qualité",
        "Longest side" => "Plus grand côté",
        "Take" => "Prendre",
        "As" => "En",
        "The pictures go in a new folder next to the video." => "Les images vont dans un nouveau dossier à côté de la vidéo.",
        "Start" => "Début",
        "End" => "Fin",
        "The end" => "La fin",
        "Keeps {t}" => "Garde {t}",
        "Keeps everything after the start" => "Garde tout après le début",
        "Cut" => "Coupe",
        "Exact" => "Exacte",
        "Fast, no re-encode" => "Rapide, sans réencoder",
        "Same picture, copied as it is, without the sound. Takes a second." => "La même image, copiée telle quelle, sans le son. Une seconde suffit.",
        "Turn" => "Tourner",
        "90° right" => "90° à droite",
        "90° left" => "90° à gauche",
        "Container" => "Conteneur",
        "Video codec" => "Codec vidéo",
        "Audio codec" => "Codec audio",
        "Resolution" => "Résolution",
        "Frame rate" => "Images par seconde",
        "Video size by" => "Taille de la vidéo par",
        "Bitrate" => "Débit",
        "Video bitrate" => "Débit vidéo",
        "Audio bitrate" => "Débit audio",
        "Sample rate" => "Fréquence",
        "High" => "Haute",
        "Good" => "Bonne",
        "Smaller" => "Plus léger",
        "Smallest" => "Le plus léger",
        "Same" => "Identique",
        "Copy" => "Copier",
        "None" => "Aucun",
        "Every frame" => "Chaque image",
        "10 a second" => "10 par seconde",
        "1 a second" => "1 par seconde",
        "Every 5 s" => "Toutes les 5 s",
        "Every 10 s" => "Toutes les 10 s",
        "Graphics card encoding" => "Encodage par la carte graphique",
        "H.264, H.265 and AV1, when the PC has one" => "H.264, H.265 et AV1, si le PC en a une",
        "None found: the processor does it" => "Aucune trouvée : le processeur s'en charge",
        // drop zone and queue
        "Add files" => "Ajouter des fichiers",
        "Drop files here" => "Déposez vos fichiers ici",
        "Videos, sounds and pictures. Nothing leaves this PC." => "Vidéos, sons et images. Rien ne quitte ce PC.",
        "Drop more files here" => "Déposez d'autres fichiers ici",
        "or click to choose them" => "ou cliquez pour les choisir",
        "Clear finished" => "Effacer les terminés",
        "Ready" => "Prêt",
        "Waiting" => "En attente",
        "Waiting for FFmpeg" => "En attente de FFmpeg",
        "{t} left" => "encore {t}",
        "Done" => "Terminé",
        "{n} pictures" => "{n} images",
        "Failed" => "Échec",
        "Cancelled" => "Annulé",
        "Save to" => "Vers",
        "Next to the original" => "À côté de l'original",
        "Convert" => "Convertir",
        "Convert {n} files" => "Convertir {n} fichiers",
        "Cancel all" => "Tout annuler",
        "Downloading FFmpeg… {n} %" => "Téléchargement de FFmpeg… {n} %",
        "The film shows here once FFmpeg is there (about 120 MB)." => "Le film se voit ici dès que FFmpeg est là (environ 120 Mo).",
        "FFmpeg is ready" => "FFmpeg est prêt",
        "FFmpeg could not be downloaded" => "FFmpeg n'a pas pu être téléchargé",
        "Save results in" => "Enregistrer les résultats dans",
        "Convert with Plume" => "Convertir avec Plume",
        "Files" => "Fichiers",
        "1 file" => "1 fichier",
        "{n} files" => "{n} fichiers",
        "1 file converted" => "1 fichier converti",
        "{n} files converted" => "{n} fichiers convertis",
        "{n} of {all} done" => "{n} sur {all} terminés",
        "What do you want?" => "Que voulez-vous ?",
        "This needs a picture" => "Il faut une image",
        "Open" => "Ouvrir",
        "Show in folder" => "Afficher dans le dossier",
        "Try again" => "Réessayer",
        "Remove from the list" => "Retirer de la liste",
        "Cancel" => "Annuler",
        "or paste copied files with Ctrl+V" => "ou collez des fichiers copiés avec Ctrl+V",
        // settings
        "Settings" => "Réglages",
        "Appearance" => "Apparence",
        "Theme" => "Thème",
        "System" => "Système",
        "Dark" => "Sombre",
        "Light" => "Clair",
        "Language" => "Langue",
        "Converting" => "Conversion",
        "Save results" => "Enregistrer les résultats",
        "Choose a folder…" => "Choisir un dossier…",
        "Keep metadata" => "Garder les métadonnées",
        "Keep the file's date" => "Garder la date du fichier",
        "The result has the date of the original, not today's." => "Le résultat a la date de l'original, pas celle du jour.",
        "Title, date, place and chapters of videos and sounds." => "Titre, date, lieu et chapitres des vidéos et des sons.",
        "Off: the processor does everything." => "Désactivé : le processeur fait tout.",
        "Looking for the graphics card's encoder…" => "Recherche de l'encodeur de la carte graphique…",
        "Found: {name}. Falls back to the processor if it fails." => "Trouvé : {name}. Le processeur prend le relais en cas d'échec.",
        "Faster H.264, H.265 and AV1 with NVIDIA, Intel or AMD." => "H.264, H.265 et AV1 plus rapides avec NVIDIA, Intel ou AMD.",
        "Explorer menu" => "Menu de l'Explorateur",
        "Adds \"Convert with Plume\" when you right-click a file." => "Ajoute « Convertir avec Plume » au clic droit sur un fichier.",
        "Installed in {path}" => "Installé dans {path}",
        "Downloaded the first time a video or a sound is converted (about 120 MB)." => {
            "Téléchargé à la première conversion d'une vidéo ou d'un son (environ 120 Mo)."
        }
        "Video and sound engine" => "Moteur vidéo et son",
        "Download now" => "Télécharger maintenant",
        "Plume Convert works on this PC: your files are never uploaded. The only download is FFmpeg, from GitHub." => {
            "Plume Convert travaille sur ce PC : vos fichiers ne sont jamais envoyés. Le seul téléchargement est FFmpeg, depuis GitHub."
        }
        "This time cannot be read. Write it like 1:15." => "Ce temps est illisible. Écrivez-le comme 1:15.",
        // messages of the worker
        "Pass 1 of 2" => "Passe 1 sur 2",
        "Pass 2 of 2" => "Passe 2 sur 2",
        "A little too big: trying again smaller" => "Un peu trop gros : nouvel essai plus léger",
        "Graphics card encoder failed: using the processor" => "L'encodeur de la carte graphique a échoué : le processeur prend le relais",
        "FFmpeg is needed for WebP" => "FFmpeg est nécessaire pour le WebP",
        "No picture or sound found in this file" => "Ni image ni son dans ce fichier",
        "The file is damaged, or is not a video or a sound" => "Le fichier est abîmé, ou n'est ni une vidéo ni un son",
        "Not a video or audio file" => "Ce n'est ni une vidéo ni un son",
        "The end must come after the start" => "La fin doit venir après le début",
        "The start is after the end of the file" => "Le début est après la fin du fichier",
        "The video's length is unknown" => "La durée de la vidéo est inconnue",
        "This file has no sound" => "Ce fichier n'a pas de son",
        "This is a picture: use the Images or GIF preset" => "C'est une image : utilisez le préréglage Images ou GIF",
        "This needs a video" => "Il faut une vidéo",
        "Too long to fit in that size" => "Trop long pour tenir dans cette taille",
        "Still too big after 3 tries" => "Encore trop lourd après 3 essais",
        "WebM needs Opus sound" => "Le WebM demande un son en Opus",
        "MOV cannot hold Opus sound" => "Le MOV ne peut pas contenir de son en Opus",
        "MOV cannot hold FLAC sound" => "Le MOV ne peut pas contenir de son en FLAC",
        "MOV cannot hold VP9 or AV1" => "Le MOV ne peut pas contenir de VP9 ni d'AV1",
        // why the FFmpeg download failed (after "FFmpeg could not be downloaded: ")
        "network unavailable" => "réseau indisponible",
        "cannot reach the download server" => "le serveur de téléchargement est injoignable",
        "download too large" => "téléchargement trop gros",
        "download cut short" => "téléchargement interrompu",
        "ffmpeg.exe not found in the archive" => "ffmpeg.exe est absent de l'archive",
        "WebM needs VP9 or AV1" => "Le WebM demande du VP9 ou de l'AV1",
        "Windows cannot read this picture (its codec may be missing)" => "Windows ne sait pas lire cette image (son codec manque peut-être)",
        "The disk is full" => "Le disque est plein",
        "FFmpeg stopped with an error" => "FFmpeg s'est arrêté sur une erreur",
        "The downloaded file is not the expected one, so nothing was installed" => "Le fichier téléchargé n'est pas celui attendu : rien n'a été installé",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holes() {
        assert_eq!(fill("Convert {n} files", &["3"]), "Convert 3 files");
        assert_eq!(fill("{a} and {b}", &["x"]), "x and ");
    }

    #[test]
    fn worker_messages_in_every_language() {
        let _lang = test_lang();
        // what the worker reports (errors, notes) is shown through tr_known: in the language in use, not only French
        set("es");
        let es = tr_known("This needs a video");
        set("de");
        let de = tr_known("FFmpeg stopped with an error");
        assert_eq!(tr_known("Pass 1 of 2"), Some("Durchgang 1 von 2"));
        set("fr");
        let fr = tr_known("This needs a video");
        assert_eq!(["Pass 1 of 2", "Pass 2 of 2"].map(tr_known), [Some("Passe 1 sur 2"), Some("Passe 2 sur 2")]);
        set("en");
        let en = tr_known("This needs a video");
        assert_eq!(es, Some("Esto necesita un vídeo"));
        assert_eq!(de, Some("FFmpeg wurde mit einem Fehler beendet"));
        assert_eq!(fr, Some("Il faut une vidéo"));
        assert_eq!(en, None);
    }

    #[test]
    fn worker_messages_have_their_french() {
        // every fixed message the worker or the download can end with (they reach the window through tr_known)
        let mut missing = Vec::new();
        for src in [include_str!("ffmpeg.rs"), include_str!("queue.rs"), include_str!("tools.rs")] {
            for line in src.lines().filter(|l| !l.trim_start().starts_with("//") && !l.contains("assert")) {
                let mut rest = line;
                while let Some(i) = rest.find("Err(\"").or_else(|| rest.find("Note(\"")) {
                    rest = &rest[i..];
                    rest = &rest[rest.find('"').unwrap_or(0) + 1..];
                    let s = &rest[..rest.find('"').unwrap_or(0)];
                    // (the ZIP reader's and the test's own words are not shown as such)
                    if !s.starts_with("zip:") && s != "no" && s != "Pictures are not converted by FFmpeg" && french_of(s).is_none() {
                        missing.push(s.to_string());
                    }
                }
            }
        }
        assert!(missing.is_empty(), "no French for {missing:?}");
    }

    #[test]
    fn every_ui_string_has_its_french() {
        // all the English the window shows through tr(), read from the sources
        let mut missing = Vec::new();
        for src in [
            include_str!("ui/paint.rs"),
            include_str!("ui/preview.rs"),
            include_str!("ui/settings_view.rs"),
            include_str!("ui/choices.rs"),
            include_str!("ui/mod.rs"),
            include_str!("opts.rs"),
        ] {
            let mut rest = src;
            while let Some(i) = rest.find("tr(\"") {
                // not push_str("…")
                let word = i > 0 && rest.as_bytes()[i - 1].is_ascii_alphanumeric() || i > 0 && rest.as_bytes()[i - 1] == b'_';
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
        // messages the window shows as they come from the worker or the download
        if french_of(crate::tools::BAD_DOWNLOAD).is_none() {
            missing.push(crate::tools::BAD_DOWNLOAD.to_string());
        }
        for p in crate::opts::Preset::ALL {
            for s in [p.name(), p.sub()] {
                if french_of(s).is_none() {
                    missing.push(s.to_string());
                }
            }
        }
        assert!(missing.is_empty(), "no French for {missing:?}");
    }
}
