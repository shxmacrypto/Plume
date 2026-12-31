//! English and French. The interface is written in English; `tr` gives the French when Plume speaks French
//! (Plume Replay's choice, otherwise the Suite's, otherwise Windows').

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

/// Japanese and Chinese: their own signs, and no space after them.
fn wide_signs() -> bool {
    use plume_ui::lang::Lang;
    plume_ui::lang::more().is_some_and(|l| matches!(l, Lang::Ja | Lang::Zh))
}

/// What happened, then what to do: "The disk is full. Make room…".
pub fn then(what: &str, next: &str) -> String {
    if wide_signs() { format!("{what}。{next}") } else { format!("{what}. {next}") }
}

/// "Ready: Island Days".
pub fn of(what: &str, whose: &str) -> String {
    if wide_signs() {
        format!("{what}：{whose}")
    } else if french() {
        format!("{what}\u{a0}: {whose}")
    } else {
        format!("{what}: {whose}")
    }
}

/// "42 %", "%42" in Turkish.
pub fn percent(n: impl std::fmt::Display) -> String {
    if plume_ui::lang::more() == Some(plume_ui::lang::Lang::Tr) { format!("%{n}") } else { format!("{n}\u{a0}%") }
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

fn fr(en: &str) -> Option<&'static str> {
    Some(match en {
        // what goes wrong (ui/mod.rs)
        "This Windows has no video part" => "Ce Windows n'a pas de partie vidéo",
        "It is an N edition: add the Media Feature Pack in the optional features of Windows, then restart the PC." => {
            "C'est une édition N : ajoutez le pack multimédia (Media Feature Pack) dans les fonctionnalités facultatives de Windows, puis redémarrez le PC."
        }
        "The graphics card refuses to encode" => "La carte graphique refuse d'encoder",
        "Windows gives no picture of the screen" => "Windows ne donne pas d'image de l'écran",
        "Update the driver of the graphics card, then try again." => "Mettez à jour le pilote de la carte graphique, puis réessayez.",
        "Update its driver, or close the other programs that record the screen. A few cards cannot record at all." => {
            "Mettez son pilote à jour, ou fermez les autres programmes qui capturent l'écran. Certaines cartes n'en sont pas capables."
        }
        "The game gives no picture" => "Le jeu ne donne pas d'image",
        "Choose the borderless window mode in the video settings of the game." => "Choisissez le mode fenêtré sans bordure dans les réglages vidéo du jeu.",
        "The picture of the game is black" => "L'image du jeu est noire",
        "Choose the borderless window mode in the video settings of the game. A few games forbid being recorded." => {
            "Choisissez le mode fenêtré sans bordure dans les réglages vidéo du jeu. Quelques jeux interdisent la capture."
        }
        "The sound of the PC is missing" => "Le son du PC manque",
        "Clips are saved without it. Check the sound output in Windows." => "Les clips sont enregistrés sans lui. Vérifiez la sortie audio dans Windows.",
        "The microphone does not answer" => "Le micro ne répond pas",
        "Clips are saved without it. Check that it is plugged in and that Windows lets apps use it." => {
            "Les clips sont enregistrés sans lui. Vérifiez qu'il est branché et que Windows laisse les applications l'utiliser."
        }
        // the window
        "Clips" => "Clips",
        "Settings" => "Réglages",
        "Plume Replay is still there" => "Plume Replay est toujours là",
        "Near the clock. To quit it, use the menu of its icon." => "Près de l'horloge. Pour le quitter, passez par le menu de son icône.",
        "Windows refused the change." => "Windows a refusé le changement.",
        "Where to save the clips" => "Où enregistrer les clips",
        "The folder of the clips cannot be opened." => "Le dossier des clips ne peut pas être ouvert.",
        // the state (ui/flow.rs)
        "Turned off" => "Désactivé",
        "Waiting for a game" => "En attente d'un jeu",
        "Is {} a game?" => "{} est-il un jeu ?",
        "If so, press {}: Plume Replay will keep its last moments." => "Si oui, appuyez sur {} : Plume Replay gardera ses derniers instants.",
        "{} is a game" => "{} est un jeu",
        "Its last moments are kept from now on." => "Ses derniers instants sont gardés à partir de maintenant.",
        "Starting" => "Démarrage",
        "Ready" => "Prêt",
        "Paused, the game is minimized" => "En pause, le jeu est réduit",
        "Game closed" => "Jeu fermé",
        "Screen" => "Écran",
        "Game" => "Jeu",
        // a clip is saved, or is not
        "Clip saved" => "Clip enregistré",
        "The disk of the chosen folder is full: the clip is in Videos › Plume Replay." => {
            "Le disque du dossier choisi est plein : le clip est dans Vidéos › Plume Replay."
        }
        "The chosen folder cannot be reached: the clip is in Videos › Plume Replay." => {
            "Le dossier choisi est introuvable : le clip est dans Vidéos › Plume Replay."
        }
        "Nothing to save" => "Rien à enregistrer",
        "No game is being captured right now." => "Aucun jeu n'est capturé en ce moment.",
        "The disk is full" => "Le disque est plein",
        "Make room on {} and press the key again: the clip is still in memory." => {
            "Faites de la place sur {} et rappuyez sur la touche : le clip est encore en mémoire."
        }
        "Make room on {}, then try again." => "Faites de la place sur {}, puis réessayez.",
        "Check the folder and press the key again: the clip is still in memory." => {
            "Vérifiez le dossier et rappuyez sur la touche : le clip est encore en mémoire."
        }
        "Your settings could not be saved. Is the disk full?" => "Vos réglages n'ont pas pu être enregistrés. Le disque est-il plein ?",
        "The clip could not be saved" => "Le clip n'a pas pu être enregistré",
        "Trial" => "Essai",
        "All works: this is what a clip looks and sounds like." => "Tout marche : voilà à quoi ressemble un clip, image et son.",
        // the tracks of a clip, as an editor shows them
        "Everything" => "Tout",
        "Microphone" => "Micro",
        // files made from a clip
        "Another clip is still being made." => "Un autre clip est encore en préparation.",
        "Copied, {}: paste it where you want." => "Copié, {} : collez-le où vous voulez.",
        "Another program holds the clipboard: try again." => "Un autre programme occupe le presse-papiers : réessayez.",
        "Saved as a new clip." => "Enregistré comme nouveau clip.",
        "See it" => "Le voir",
        "The new clip cannot be read." => "Le nouveau clip est illisible.",
        "This clip cannot be read." => "Ce clip est illisible.",
        "This clip cannot be read" => "Ce clip est illisible",
        "The graphics card refused to encode this clip." => "La carte graphique a refusé d'encoder ce clip.",
        "Too long for that size: keep a shorter part." => "Trop long pour ce poids : gardez une partie plus courte.",
        "The disk refused the new file. Is it full?" => "Le disque a refusé le nouveau fichier. Est-il plein ?",
        // the icon near the clock
        "{} s" => "{} s",
        "{} min" => "{} min",
        "Save a clip ({})" => "Enregistrer un clip ({})",
        "Copy the last clip" => "Copier le dernier clip",
        "Keep the last moments of games" => "Garder les derniers instants des jeux",
        "Open Plume Replay" => "Ouvrir Plume Replay",
        "Folder of the clips" => "Dossier des clips",
        "Quit" => "Quitter",
        // the keys, the word over the game, the icon near the clock
        "Middle mouse button" => "Bouton central de la souris",
        "Mouse button 4" => "Bouton 4 de la souris",
        "Mouse button 5" => "Bouton 5 de la souris",
        "Space" => "Espace",
        "Print Screen" => "Impr. écran",
        "Insert" => "Inser",
        "Home" => "Origine",
        "End" => "Fin",
        "End (key)" => "Fin",
        "Page Up" => "Page préc.",
        "Page Down" => "Page suiv.",
        "Pause" => "Pause",
        "Pause (key)" => "Pause",
        "Scroll Lock" => "Arrêt défil.",
        // the clips and what is done with them
        "Copied: paste it where you want." => "Copié : collez-le où vous voulez.",
        "{} clips copied: paste them where you want." => "{} clips copiés : collez-les où vous voulez.",
        "The folder of the clips cannot be reached." => "Le dossier des clips est inaccessible.",
        "This clip is no longer there." => "Ce clip n'est plus là.",
        "These clips are no longer there." => "Ces clips ne sont plus là.",
        "In the Recycle Bin." => "Dans la Corbeille.",
        "{} clips are in the Recycle Bin." => "{} clips sont dans la Corbeille.",
        "This clip is open in another program: it was not deleted." => "Ce clip est ouvert dans un autre programme : il n'a pas été supprimé.",
        "The Recycle Bin cannot take this clip: it was not deleted." => "La Corbeille ne peut pas prendre ce clip : il n'a pas été supprimé.",
        "These clips were not deleted: they are open in another program, or the Recycle Bin cannot take them." => {
            "Ces clips n'ont pas été supprimés : ils sont ouverts dans un autre programme, ou la Corbeille ne peut pas les prendre."
        }
        "In the Recycle Bin: {}. Not deleted: {}, open in another program or refused by the Recycle Bin." => {
            "Dans la Corbeille : {}. Toujours dans le dossier : {}, à cause d'un autre programme ou d'un refus de la Corbeille."
        }
        "The folder of the clip cannot be opened." => "Le dossier du clip ne s'ouvre pas.",
        "Windows cannot open this clip." => "Windows n'arrive pas à ouvrir ce clip.",
        "Plume Cut is not installed." => "Plume Cut n'est pas installé.",
        "Plume Cut did not start." => "Plume Cut n'a pas démarré.",
        // the list of clips, the sidebar
        "{} of {} · {}" => "{} sur {} · {}",
        "All clips" => "Tous les clips",
        "Favourites" => "Favoris",
        "Saving the clip" => "Création du clip",
        "{} saves a clip" => "{} enregistre un clip",
        "No microphone" => "Pas de micro",
        "No sound from the PC" => "Pas de son du PC",
        "No key is chosen" => "Aucune touche choisie",
        "Another program uses this key too" => "Un autre programme utilise aussi cette touche",
        "Save" => "Enregistrer",
        "Turn on" => "Activer",
        "Yes" => "Oui",
        "No" => "Non",
        "{} of clips" => "{} de clips",
        "{} free" => "{} libres",
        "Games" => "Jeux",
        "Type a name." => "Tapez un nom.",
        "Another clip has this name." => "Un autre clip porte ce nom.",
        "The file is in use: try again." => "Fichier utilisé : réessayez.",
        "Add to favourites" => "Ajouter aux favoris",
        "Remove from favourites" => "Retirer des favoris",
        "Copy" => "Copier",
        "Delete" => "Supprimer",
        "Del" => "Suppr",
        "Play" => "Lecture",
        "Enter" => "Entrée",
        "Rename" => "Renommer",
        "Show in folder" => "Afficher dans le dossier",
        "Open in Plume Cut" => "Ouvrir dans Plume Cut",
        "Search" => "Rechercher",
        "Clear the search" => "Effacer la recherche",
        "1 clip" => "1 clip",
        "{} clips" => "{} clips",
        "Favourite" => "Favori",
        "Unselect" => "Désélectionner",
        "Select" => "Sélectionner",
        "Name of the clip" => "Nom du clip",
        "1 selected" => "1 sélectionné",
        "{} selected" => "{} sélectionnés",
        "Making the copy" => "Copie en préparation",
        "Making the new clip" => "Nouveau clip en préparation",
        "Stop" => "Arrêter",
        "Unselect all" => "Tout désélectionner",
        "Play, then press {}." => "Jouez, puis appuyez sur {}.",
        "Play, then save what just happened." => "Jouez, puis gardez ce qui vient de se passer.",
        "The last minute of the game is kept while it runs." => "La dernière minute du jeu est gardée tant qu'il est ouvert.",
        "The last {} minutes of the game are kept while it runs." => "Les {} dernières minutes du jeu sont gardées tant qu'il est ouvert.",
        "The last {} seconds of the game are kept while it runs." => "Les {} dernières secondes du jeu sont gardées tant qu'il est ouvert.",
        "Plume Replay is turned off: nothing is kept." => "Plume Replay est désactivé : rien n'est gardé.",
        "No key is chosen yet." => "Aucune touche n'est encore choisie.",
        "Choose a key" => "Choisir une touche",
        "Try it now" => "Essayer maintenant",
        "Capturing five seconds of the screen" => "Capture de cinq secondes de l'écran",
        "The folder of the clips cannot be reached" => "Le dossier des clips est inaccessible",
        "Is its disk plugged in?" => "Son disque est-il branché ?",
        "Copy under {} MB" => "Copier à moins de {} Mo",
        "Reading the folder of the clips" => "Lecture du dossier des clips",
        "Nothing found for “{}”." => "Rien trouvé pour « {} ».",
        "No favourite yet: press the star of a clip." => "Aucun favori : cliquez sur l'étoile d'un clip.",
        "New clip" => "Nouveau clip",
        // the page of one clip
        "Open with another program" => "Ouvrir avec un autre programme",
        "Give the clip a name." => "Donnez un nom au clip.",
        "Another clip already has this name." => "Un autre clip porte déjà ce nom.",
        "This clip cannot be renamed now: another program is using it." => "Impossible de renommer ce clip pour l'instant : un autre programme l'utilise.",
        "Back" => "Retour",
        "Previous clip" => "Clip précédent",
        "Next clip" => "Clip suivant",
        "Frame for phones" => "Cadre pour téléphone",
        "Previous frame" => "Image précédente",
        "Next frame" => "Image suivante",
        "Copy this frame" => "Copier cette image",
        "Exit full screen" => "Quitter le plein écran",
        "Full screen" => "Plein écran",
        "Volume" => "Volume",
        "Turn the sound on" => "Rétablir le son",
        "Mute" => "Couper le son",
        "Repeat the kept part" => "Répéter la partie gardée",
        "Repeat the clip" => "Répéter le clip",
        "Double-click to keep everything again" => "Double-cliquez pour tout garder à nouveau",
        "Start" => "Début",
        "The start moves in small steps: the quality stays that of the original" => "Le début avance par petits pas : la qualité reste celle de l'original",
        "Length" => "Durée",
        "about {}" => "environ {}",
        "Trim this clip" => "Raccourcir ce clip",
        "Trimming sends the whole clip to the Recycle Bin" => "Raccourcir envoie le clip entier à la Corbeille",
        "Trimming the clip…" => "Raccourcissement du clip…",
        "Trimmed. The whole clip is in the Recycle Bin." => "Clip raccourci. Le clip entier est dans la Corbeille.",
        "The clip could not be replaced: the part is saved as a new clip." => {
            "Le clip n'a pas pu être remplacé : le passage est enregistré comme nouveau clip."
        }
        "Pull the two ends to keep the best part" => "Tirez les deux bords pour garder le meilleur",
        "Cancel" => "Annuler",
        "Slide the frame over what matters" => "Placez le cadre sur l'essentiel",
        "Already under {} MB" => "Déjà moins de {} Mo",
        "Save as a new clip" => "Créer un nouveau clip",
        "For phones" => "Pour téléphone",
        "This clip is already vertical" => "Ce clip est déjà vertical",
        "More" => "Plus",
        "Making the small copy…" => "Préparation de la copie allégée…",
        "Making the clip for phones…" => "Préparation du clip pour téléphone…",
        "Copying the part…" => "Copie de la partie gardée…",
        "Making the copy…" => "Préparation de la copie…",
        "Making the new clip…" => "Création du nouveau clip…",
        "The file is damaged, or Windows has no way to play it." => "Le fichier est abîmé, ou Windows ne sait pas le lire.",
        // the settings, the first start
        "Windows keeps F12 for itself: add Ctrl, Alt or Win." => "Windows se réserve F12 : ajoutez Ctrl, Alt ou Win.",
        "Add Ctrl, Alt or Win: a letter alone is pressed all the time in a game." => {
            "Ajoutez Ctrl, Alt ou Win : seule, cette touche sert tout le temps dans un jeu."
        }
        "This key cannot be used: try another one." => "Cette touche ne peut pas servir : essayez-en une autre.",
        "System" => "Système",
        "Press a key…" => "Appuyez sur une touche…",
        "No key" => "Aucune",
        "Escape keeps it as it was, Delete leaves none." => "Échap pour annuler, Suppr pour n'avoir aucune touche.",
        "Another program uses this key too: both will answer." => "Un autre programme utilise aussi cette touche : les deux répondront.",
        "Without a key, clips are saved from this window or from the icon near the clock." => {
            "Sans touche, les clips s'enregistrent depuis cette fenêtre ou depuis l'icône près de l'horloge."
        }
        "Key that saves a clip" => "Touche qui enregistre un clip",
        "About {} of memory." => "Environ {} de mémoire.",
        "How long a clip is" => "Durée d'un clip",
        "Your voice, in the clips." => "Votre voix, dans les clips.",
        "Start with Windows" => "Démarrer avec Windows",
        "Without its window: only the icon near the clock." => "Sans sa fenêtre : seulement l'icône près de l'horloge.",
        "This folder cannot be reached" => "Ce dossier est introuvable",
        "Meanwhile, clips go to Videos › Plume Replay." => "En attendant, les clips vont dans Vidéos › Plume Replay.",
        "Captured" => "Capturé",
        "Never captured" => "Jamais capturé",
        "Forget {}" => "Oublier {}",
        "No other program is open." => "Aucun autre programme n'est ouvert.",
        "Other programs…" => "Autres programmes…",
        "Windows' default microphone" => "Le micro par défaut de Windows",
        "The last moments of the game start again from zero." => "Les derniers instants du jeu repartent de zéro.",
        "While this microphone is in use, Windows lowers the sound of the headset to that of a phone call." => {
            "Tant que ce micro est utilisé, Windows réduit le son du casque à celui d'un appel téléphonique."
        }
        "In memory only, until you press the key." => "Seulement en mémoire, tant que vous n'appuyez pas sur la touche.",
        "Lighter" => "Légère",
        "Normal" => "Normale",
        "Best" => "Maximale",
        "Same as the game" => "Comme le jeu",
        "About {} a minute." => "Environ {} par minute.",
        "Quality" => "Qualité",
        "Height at most" => "Hauteur maximale",
        "Frames per second" => "Images par seconde",
        "Show the pointer" => "Montrer le pointeur",
        "The game only" => "Le jeu seul",
        "Nothing" => "Rien",
        "On this Windows, it may crackle after a while." => "Sur cette version de Windows, le son peut grésiller au bout d'un moment.",
        "What is heard" => "Ce qu'on entend",
        "Without a game, the main screen is captured with everything you hear." => "Sans jeu, l'écran principal est capturé avec tout ce qu'on entend.",
        "Calls and music too, not only the game." => "Les appels et la musique aussi, pas seulement le jeu.",
        "No microphone is plugged in." => "Aucun micro n'est branché.",
        "This microphone is not plugged in: the default one takes its place." => "Ce micro n'est pas branché : celui par défaut le remplace.",
        "Which microphone" => "Quel micro",
        "Loudness of the voice" => "Volume de la voix",
        "The voice on a track of its own" => "La voix sur sa propre piste",
        "For editing: your voice alone, beside the track that has everything." => "Pour le montage : votre voix seule, à côté de la piste qui contient tout.",
        "Games are recognized by themselves" => "Les jeux sont reconnus tout seuls",
        "Add a game that was missed, or a program to ignore." => "Ajoutez un jeu oublié, ou un programme à ignorer.",
        "Add a program that is open" => "Ajouter un programme ouvert",
        "Everything on the screen can then be in a clip: messages, passwords, private pages." => {
            "Tout ce qui est à l'écran peut alors être dans un clip : messages, mots de passe, pages privées."
        }
        "Capture the main screen when no game runs" => "Capturer l'écran principal quand aucun jeu ne tourne",
        "Play a sound" => "Jouer un son",
        "Hear it" => "Écouter",
        "Its volume" => "Son volume",
        "Show a message over the game" => "Afficher un message par-dessus le jeu",
        "In a corner, for two seconds. It is never in the clips." => "Dans un coin, pendant deux secondes. Il n'est jamais dans les clips.",
        "Change…" => "Changer…",
        "Open" => "Ouvrir",
        "Usual folder" => "Dossier habituel",
        "The clips go to" => "Les clips vont dans",
        "Room left on this disk" => "Place libre sur ce disque",
        "The disk is nearly full." => "Le disque est presque plein.",
        "Small copies weigh at most" => "Poids maximal des copies allégées",
        "Discord without Nitro takes 20 MB." => "Discord sans Nitro accepte 20 Mo.",
        "Dark" => "Sombre",
        "Light" => "Clair",
        "Theme" => "Thème",
        "Language" => "Langue",
        "Processor" => "Processeur",
        "of all its cores" => "de tous ses cœurs",
        "Graphics card" => "Carte graphique",
        "video part: {}" => "partie vidéo : {}",
        "Memory" => "Mémoire",
        "with what is kept" => "avec ce qui est gardé",
        "Picture" => "Image",
        "Same shape as on the screen" => "Même forme qu'à l'écran",
        "A game in 4:3 that your screen stretches is stretched in the clip too." => "Un jeu en 4:3 que votre écran étire est étiré dans le clip aussi.",
        "Sound" => "Son",
        "When a clip is saved" => "Quand un clip est enregistré",
        "Files" => "Fichiers",
        "Plume Replay never deletes a clip by itself." => "Plume Replay ne supprime jamais un clip de lui-même.",
        "What it costs" => "Ce qu'il coûte",
        "Measured now, for Plume Replay alone. No game is being captured: what you see is only this window." => {
            "Mesuré maintenant, pour Plume Replay seul. Aucun jeu n'est capturé : ce que vous voyez, c'est seulement cette fenêtre."
        }
        "Measured now, every two seconds, for Plume Replay alone, this window included." => {
            "Mesuré maintenant, toutes les deux secondes, pour Plume Replay seul, cette fenêtre comprise."
        }
        "Nothing is sent anywhere: Plume Replay never uses the network." => "Rien n'est envoyé nulle part : Plume Replay n'utilise jamais le réseau.",
        "Version {}. Its updates come with Plume Suite." => "Version {}. Ses mises à jour arrivent avec Plume Suite.",
        "Keep what just happened." => "Gardez ce qui vient de se passer.",
        "Plume Replay keeps the last moments of your game in memory. One key saves them as a clip." => {
            "Plume Replay garde en mémoire les derniers instants de votre jeu. Une touche en fait un clip."
        }
        "Nothing is sent anywhere." => "Rien n'est envoyé nulle part.",
        "Your voice, in the clips. What the PC plays is already in them, calls included." => {
            "Votre voix, dans les clips. Ce que joue le PC y est déjà, appels compris."
        }
        "The trial captures five seconds of this screen and of the sound, saves them as a clip and plays it." => {
            "L'essai capture cinq secondes de cet écran et du son, en fait un clip et le lit."
        }
        "Capturing the screen: {} s" => "Capture de l'écran : {} s",
        "The clip is on its way…" => "Le clip arrive…",
        "Try it" => "Essayer",
        "Get started" => "Commencer",
        // What it costs, settings, first start
        "About {} of memory in 1080p." => "Environ {} de mémoire en 1080p.",
        "About {} a minute in 1080p." => "Environ {} par minute en 1080p.",
        // The clips on the disk and what is done with them outside
        "Only one clip is copied: the rest is no longer there." => "Un seul clip est copié : le reste n'est plus là.",
        "{} clips copied. The rest is no longer there." => "{} clips copiés. Le reste n'est plus là.",
        _ => return None,
    })
}
