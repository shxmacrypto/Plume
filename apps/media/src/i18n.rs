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

/// "November 2026" / "Novembre 2026" / "2026年11月".
pub fn month_year(year: i64, month: u32) -> String {
    plume_ui::dates::month_year(plume_ui::dates::lang(french()), year, month)
}

/// "14 November 2026, 18:05" / "14 novembre 2026, 18:05" / "14. November 2026, 18:05".
pub fn date_time(year: i64, month: u32, day: u32, h: u32, m: u32) -> String {
    use plume_ui::{dates, lang::Lang};
    match dates::lang(french()) {
        // (the day first in English too, as it was written before the other languages)
        l @ (Lang::En | Lang::Fr) => format!("{day} {} {year}, {h:02}:{m:02}", dates::month(l, month)),
        l @ (Lang::Ja | Lang::Zh) => format!("{} {h:02}:{m:02}", dates::date(l, day, month, year)),
        l => format!("{}, {h:02}:{m:02}", dates::date(l, day, month, year)),
    }
}

pub fn tr(en: &'static str) -> &'static str {
    if let Some(t) = crate::i18n_more::tr(en) {
        return t;
    }
    if !french() {
        return en;
    }
    match en {
        "Timeline" => "Chronologie",
        "Videos" => "Vidéos",
        "Folders" => "Dossiers",
        "Favorites" => "Favoris",
        "Settings" => "Réglages",
        "Add a folder" => "Ajouter un dossier",
        "Library" => "Bibliothèque",
        "Photos and videos" => "Photos et vidéos",
        "Looking for photos and videos…" => "Recherche des photos et vidéos…",
        "No photos or videos yet" => "Pas encore de photos ni de vidéos",
        "Add a folder to see its photos and videos here." => "Ajoutez un dossier pour voir ici ses photos et vidéos.",
        "No favorites yet" => "Pas encore de favoris",
        "Press the star on a photo or a video to find it here." => "Appuyez sur l'étoile d'une photo ou d'une vidéo pour la retrouver ici.",
        "No videos yet" => "Pas encore de vidéos",
        "{n} items" => "{n} éléments",
        "1 item" => "1 élément",
        "{n} folders" => "{n} dossiers",
        "1 folder" => "1 dossier",
        "Back" => "Retour",
        "Previous" => "Précédent",
        "Next" => "Suivant",
        "Zoom in" => "Agrandir",
        "Zoom out" => "Réduire",
        "Rotate left" => "Pivoter à gauche",
        "Rotate right" => "Pivoter à droite",
        "Favorite" => "Favori",
        "Info" => "Infos",
        "Slideshow" => "Diaporama",
        "Full screen" => "Plein écran",
        "Exit full screen" => "Quitter le plein écran",
        "Play" => "Lecture",
        "Pause" => "Pause",
        "Mute" => "Couper le son",
        "Volume" => "Volume",
        "Speed" => "Vitesse",
        "Normal" => "Normale",
        "Subtitles" => "Sous-titres",
        "Subtitles sooner" => "Sous-titres plus tôt",
        "Subtitles later" => "Sous-titres plus tard",
        "Subtitles: {n} ms" => "Sous-titres : {n} ms",
        "Off" => "Désactivés",
        "Audio track" => "Piste audio",
        "Track" => "Piste",
        "Loading…" => "Chargement…",
        "This picture can't be opened." => "Impossible d'ouvrir cette image.",
        "This video can't be played." => "Impossible de lire cette vidéo.",
        "Windows has no codec for this format. HEIC and RAW need the free extensions from the Microsoft Store." => {
            "Windows n'a pas de codec pour ce format. HEIC et RAW demandent les extensions gratuites du Microsoft Store."
        }
        "File" => "Fichier",
        "Folder" => "Dossier",
        "Dimensions" => "Dimensions",
        "Size" => "Taille",
        "Taken" => "Prise le",
        "Modified" => "Modifié le",
        "Camera" => "Appareil",
        "Lens" => "Objectif",
        "Exposure" => "Exposition",
        "Location" => "Lieu",
        "Duration" => "Durée",
        "Audio tracks" => "Pistes audio",
        "Flash fired" => "Flash déclenché",
        "No flash" => "Sans flash",
        "Rotated" => "Pivotée",
        "Rotated in Plume Media only: this format can't be rewritten without loss." => {
            "Pivotée dans Plume Media seulement : ce format ne peut pas être réécrit sans perte."
        }
        "Couldn't rotate the file." => "Impossible de pivoter le fichier.",
        "Rotate the file itself?" => "Faire pivoter le fichier lui-même ?",
        "Rotating rewrites {name}, and this format can't keep: {lost}. Rotate it in Plume Media only (the file stays as it is), or rewrite the file anyway?" => {
            "Faire pivoter réécrit {name}, et ce format ne peut pas garder : {lost}. Le faire pivoter dans Plume Media seulement (le fichier reste tel quel), ou réécrire le fichier quand même ?"
        }
        "its colour depth" => "sa profondeur de couleur",
        "its colour profile" => "son profil de couleur",
        "its metadata (date taken, camera, text)" => "ses métadonnées (date de prise de vue, appareil, texte)",
        "Cancel" => "Annuler",
        "In Plume Media only" => "Dans Plume Media",
        "Rewrite anyway" => "Réécrire quand même",
        "Rotated in Plume Media only: the file was not changed." => "Pivotée dans Plume Media seulement : le fichier n'a pas changé.",
        "Added to favorites" => "Ajoutée aux favoris",
        "Removed from favorites" => "Retirée des favoris",
        "Resuming at {t}" => "Reprise à {t}",
        "Start over" => "Recommencer",
        "Open" => "Ouvrir",
        "Show in File Explorer" => "Afficher dans l'Explorateur",
        "Add to favorites" => "Ajouter aux favoris",
        "Remove from favorites" => "Retirer des favoris",
        "Appearance" => "Apparence",
        "Theme" => "Thème",
        "System" => "Système",
        "Dark" => "Sombre",
        "Light" => "Clair",
        "Language" => "Langue",
        "Library folders" => "Dossiers de la bibliothèque",
        "Their subfolders are included." => "Leurs sous-dossiers sont inclus.",
        "Remove" => "Retirer",
        "Photos" => "Photos",
        "Opening zoom" => "Zoom à l'ouverture",
        "Fit" => "Ajuster",
        "Fill" => "Remplir",
        "Actual size" => "Taille réelle",
        "Fit: whole picture, small ones are not enlarged. Fill: whole picture, as large as the window." => {
            "Ajuster : l'image entière, les petites ne sont pas agrandies. Remplir : l'image entière, aussi grande que la fenêtre."
        }
        "Slideshow speed" => "Vitesse du diaporama",
        "{n} s per photo" => "{n} s par photo",
        "Thumbnail size" => "Taille des vignettes",
        "Small" => "Petites",
        "Medium" => "Moyennes",
        "Large" => "Grandes",
        "Open with" => "Ouvrir avec",
        "Offer Plume Media in Windows' \"Open with\" menu for photos and videos." => {
            "Proposer Plume Media dans le menu « Ouvrir avec » de Windows pour les photos et vidéos."
        }
        "Add to \"Open with\"" => "Ajouter à « Ouvrir avec »",
        "Remove from \"Open with\"" => "Retirer de « Ouvrir avec »",
        "Added to \"Open with\"" => "Ajouté à « Ouvrir avec »",
        "Removed from \"Open with\"" => "Retiré de « Ouvrir avec »",
        "Thumbnails" => "Vignettes",
        "{n} on disk" => "{n} sur le disque",
        "Clear" => "Vider",
        "Thumbnails cleared" => "Vignettes effacées",
        "Rescan" => "Actualiser",
        "Keyboard shortcuts" => "Raccourcis clavier",
        "Photos: ← → previous / next, + − zoom, 0 fit, 1 actual size, R rotate, I info, F full screen, S slideshow, Ctrl+D favorite." => {
            "Photos : ← → précédente / suivante, + − zoom, 0 ajuster, 1 taille réelle, R pivoter, I infos, F plein écran, S diaporama, Ctrl+D favori."
        }
        "Videos: Space play / pause, ← → 5 s, ↑ ↓ volume, M mute, F full screen, C subtitles, [ ] speed, Page Up / Down previous / next." => {
            "Vidéos : Espace lecture / pause, ← → 5 s, ↑ ↓ volume, M couper le son, F plein écran, C sous-titres, [ ] vitesse, Page préc. / suiv. précédente / suivante."
        }
        "Nothing goes online: your photos and videos stay on this PC." => "Rien ne passe par Internet : vos photos et vidéos restent sur ce PC.",
        "About" => "À propos",
        "{a} of {b}" => "{a} sur {b}",
        "Slideshow: Esc to stop" => "Diaporama : Échap pour arrêter",
        "Settings saved" => "Réglages enregistrés",
        "Folder added" => "Dossier ajouté",
        "Already in the library" => "Déjà dans la bibliothèque",
        "No library folder yet" => "Aucun dossier pour l'instant",
        "Pinned" => "Épinglés",
        "Pin a folder" => "Épingler un dossier",
        "Drop to pin" => "Déposer pour épingler",
        "Pin to sidebar" => "Épingler dans la barre latérale",
        "Unpin from sidebar" => "Retirer de la barre latérale",
        "Pin its folder to the sidebar" => "Épingler son dossier dans la barre latérale",
        "Folder pinned" => "Dossier épinglé",
        "{n} folders pinned" => "{n} dossiers épinglés",
        "Already pinned" => "Déjà épinglé",
        "Unpinned" => "Retiré de la barre latérale",
        "Rename" => "Renommer",
        "Move up" => "Monter",
        "Move down" => "Descendre",
        "All" => "Tout",
        "Date taken" => "Date de prise de vue",
        "Date modified" => "Date de modification",
        "Include subfolders" => "Inclure les sous-dossiers",
        "Show all" => "Tout afficher",
        "Nothing to show here" => "Rien à afficher ici",
        "This folder has no photos or videos." => "Ce dossier ne contient ni photo ni vidéo.",
        "Nothing matches this filter in this folder." => "Rien ne correspond à ce filtre dans ce dossier.",
        "Select" => "Sélectionner",
        "Select all" => "Tout sélectionner",
        "{n} selected" => "{n} sélectionnés",
        "Copy" => "Copier",
        "Copied" => "Copié",
        "Move to the Recycle Bin" => "Mettre à la Corbeille",
        "Move to the Recycle Bin?" => "Mettre à la Corbeille ?",
        "Until you empty it, the Recycle Bin can give everything back." => "Tant que vous ne la videz pas, la Corbeille peut tout rendre.",
        "Moved to the Recycle Bin" => "Mis à la Corbeille",
        "{n} files could not be moved to the Recycle Bin." => "{n} fichiers n'ont pas pu aller à la Corbeille.",
        "Film strip" => "Bande de vignettes",
        "Fill also enlarges small pictures." => "Remplir agrandit aussi les petites images.",
        "Open in Plume Cut" => "Ouvrir dans Plume Cut",
        "Search" => "Rechercher",
        "Clear the search" => "Effacer la recherche",
        "Nothing found" => "Rien trouvé",
        "Try a name, a folder, a year, a month, a camera or a place." => "Essayez un nom, un dossier, une année, un mois, un appareil photo ou un lieu.",
        "Its folder can't be reached right now." => "Son dossier est injoignable pour le moment.",
        "This file can't be reached right now." => "Ce fichier est injoignable pour le moment.",
        _ => en,
    }
}

/// Tests that change the language take this first (the language is global).
#[cfg(test)]
pub static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holes_and_months() {
        let _l = TEST_LOCK.lock();
        assert_eq!(fill("{a} of {b}", &["3", "10"]), "3 of 10");
        set("fr");
        assert_eq!(month_year(2026, 8), "Août 2026");
        assert_eq!(tr("Videos"), "Vidéos");
        set("en");
        assert_eq!(month_year(2026, 11), "November 2026");
    }
}
