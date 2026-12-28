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

/// `tr(en)`, its holes filled: `args` as the holes come in the English text. A translation may need another order.
pub fn filled(en: &'static str, args: &[&str]) -> String {
    by_name(en, tr(en), args)
}

fn holes(s: &str) -> impl Iterator<Item = &str> {
    s.split('{').skip(1).filter_map(|p| p.split_once('}').map(|h| h.0))
}

fn by_name(en: &str, said: &str, args: &[&str]) -> String {
    let named: Vec<&str> = holes(said).map(|h| holes(en).position(|e| e == h).and_then(|i| args.get(i)).copied().unwrap_or("")).collect();
    fill(said, &named)
}

pub fn tr(en: &'static str) -> &'static str {
    if let Some(t) = crate::i18n_more::tr(en) {
        return t;
    }
    if !french() {
        return en;
    }
    match en {
        "Home" => "Accueil",
        // why a link gave nothing (import.rs)
        "This link is not from Spotify, Apple Music, Deezer, SoundCloud or YouTube." => {
            "Ce lien ne vient pas de Spotify, Apple Music, Deezer, SoundCloud ou YouTube."
        }
        "Use a Spotify playlist, album or song link." => "Utilisez le lien d'une playlist, d'un album ou d'un titre Spotify.",
        "Use a Deezer playlist, album or song link." => "Utilisez le lien d'une playlist, d'un album ou d'un titre Deezer.",
        "No songs found at this link. Is the playlist public?" => "Aucun titre trouvé avec ce lien. La playlist est-elle publique ?",
        "The page behind this link could not be read." => "La page de ce lien n'a pas pu être lue.",
        // the lists of songs: finding, sorting, undoing (ui/order.rs)
        "Find in this list" => "Chercher dans cette liste",
        "Sort by" => "Trier par",
        "Playlist order" => "Ordre de la playlist",
        "Artist and album" => "Artiste et album",
        "Songs are moved in the playlist's own order: clear the search and the sorting first." => {
            "Les titres se déplacent dans l'ordre de la playlist : effacez d'abord la recherche et le tri."
        }
        "Undo" => "Annuler",
        "Removed from {s}" => "Retiré de {s}",
        "{s}: the songs are back." => "{s} : les titres sont de retour.",
        "Removed from the queue" => "Retiré de la file",
        "Queue cleared" => "File vidée",
        "Back in the queue" => "De retour dans la file",
        "Undo a move, or put back songs taken out" => "Annuler un déplacement, ou remettre les titres retirés",
        // what the controls without a word do (ui/paint.rs `name_of`)
        "Show the names" => "Afficher les noms",
        "Hide the names" => "Masquer les noms",
        "Place in the song" => "Position dans le titre",
        "Mute" => "Couper le son",
        "One word at a time" => "Un mot à la fois",
        "Pink" => "Rose",
        "Teal" => "Bleu-vert",
        "Blue" => "Bleu",
        "Green" => "Vert",
        "Orange" => "Orange",
        "Violet" => "Violet",
        "White" => "Blanc",
        // Settings > Phone: the link with the person's own phone (ui/phone.rs)
        "Phone" => "Téléphone",
        "Your music on your phone" => "Votre musique sur votre téléphone",
        "Off by default. Works while Plume Music is open on this PC." => "Désactivé par défaut. Fonctionne tant que Plume Music est ouvert sur ce PC.",
        "Status" => "État",
        "Starting…" => "Démarrage…",
        "Waiting for your phone" => "En attente de votre téléphone",
        "Connected: {name}" => "Connecté : {name}",
        "Cannot reach the relay. Trying again…" => "Impossible de joindre le relais. Nouvel essai…",
        "The relay does not offer this yet." => "Le relais ne propose pas encore ceci.",
        "Your phone and this PC could not reach each other directly. Try with both on the same Wi-Fi." => {
            "Votre téléphone et ce PC n'ont pas pu se joindre directement. Essayez avec les deux sur le même Wi-Fi."
        }
        "Link a phone" => "Associer un téléphone",
        "Shows a code to scan with your phone's camera." => "Affiche un code à scanner avec l'appareil photo de votre téléphone.",
        "Scan this code with your phone's camera. It works once, within 5 minutes." => {
            "Scannez ce code avec l'appareil photo de votre téléphone. Il ne sert qu'une fois, dans les 5 minutes."
        }
        "Time left: {m}:{s}" => "Temps restant : {m}:{s}",
        "Link this phone? {name}" => "Associer ce téléphone ? {name}",
        "Only if it is your phone, the one that just scanned the code." => "Seulement si c'est votre téléphone, celui qui vient de scanner le code.",
        "Link" => "Associer",
        "No" => "Non",
        "Linked: {date}" => "Associé : {date}",
        "A phone asks to be linked" => "Un téléphone demande à être associé",
        "Phone linked: {name}" => "Téléphone associé : {name}",
        "Phone connected: {name}" => "Téléphone connecté : {name}",
        "FFmpeg is not installed: songs your phone cannot play as they are will not be sent." => {
            "FFmpeg n'est pas installé : les titres que votre téléphone ne peut pas lire tels quels ne lui seront pas envoyés."
        }
        "Your phone asks, and this PC sends it the song straight, encrypted; a song received once plays on the phone even with the PC off and the screen locked." => {
            "Votre téléphone demande, et ce PC lui envoie le titre directement, chiffré ; un titre reçu une fois se lit sur le téléphone même PC éteint et écran verrouillé."
        }
        "Direct" => "Direct",
        "Through the relay" => "Par le relais",
        "The relay's daily limit for your phone is reached. A direct connection still works." => {
            "La limite quotidienne du relais pour votre téléphone est atteinte. Une connexion directe fonctionne toujours."
        }
        "Keep serving my phone when I close Plume Music" => "Continuer à servir mon téléphone quand je ferme Plume Music",
        "Plume Music then waits near the clock, silent. The PC must be on, not asleep, with Plume Music started." => {
            "Plume Music attend alors près de l'horloge, en silence. Le PC doit être allumé, pas en veille, avec Plume Music lancé."
        }
        "This PC goes to sleep after {n} minutes: your phone cannot reach it then." => {
            "Ce PC se met en veille après {n} minutes : votre téléphone ne peut plus le joindre ensuite."
        }
        "Plume Music: serving your phone" => "Plume Music : au service de votre téléphone",
        "Open Plume Music" => "Ouvrir Plume Music",
        "Stop serving my phone" => "Arrêter de servir mon téléphone",
        "Quit" => "Quitter",
        "The phone can only list and fetch your songs: it cannot change anything on this PC." => {
            "Le téléphone peut seulement lister et récupérer vos titres : il ne peut rien changer sur ce PC."
        }
        // "For you" (ui/foryou.rs)
        "For you" => "Pour vous",
        "Your mixes" => "Vos mix",
        "Because you listen to {g}" => "Parce que vous écoutez {g}",
        "{g} mix" => "Mix {g}",
        // the Recap and the listening history (ui/recap.rs)
        "Recap" => "Récap",
        "This month" => "Ce mois-ci",
        "This year" => "Cette année",
        "All time" => "Depuis le début",
        "Time listened" => "Temps d'écoute",
        "{h} h {m} min" => "{h} h {m} min",
        "{m} min" => "{m} min",
        "1 play" => "1 écoute",
        "Different songs" => "Titres différents",
        "Different artists" => "Artistes différents",
        "Best streak" => "Meilleure série",
        "1 day" => "1 jour",
        "{n} days" => "{n} jours",
        "You listen most" => "Vous écoutez le plus",
        "around {h}" => "vers {h}",
        "Top artists" => "Artistes les plus écoutés",
        "Top songs" => "Titres les plus écoutés",
        "Top genres" => "Genres les plus écoutés",
        "Top genre" => "Genre favori",
        "Genres show once For you has learned the genres of your songs." => "Les genres s'affichent une fois que Pour vous connaît les genres de vos titres.",
        "Save as picture" => "Enregistrer en image",
        "PNG picture" => "Image PNG",
        "Picture saved" => "Image enregistrée",
        "Could not save the picture." => "Impossible d'enregistrer l'image.",
        "My Recap" => "Mon récap",
        "{n} artists" => "{n} artistes",
        "Listening history is off" => "L'historique d'écoute est désactivé",
        "Your Recap is made from the songs you listen to, kept on this PC only. Turn the history on to start it." => {
            "Votre récap est fait des titres que vous écoutez, gardés sur ce PC uniquement. Activez l'historique pour le commencer."
        }
        "Turn it on" => "L'activer",
        "Your Recap fills in as you listen" => "Votre récap se remplit à mesure que vous écoutez",
        "Not enough songs for this period yet. Your history goes back to {d}: try a longer period, or listen a little." => {
            "Pas encore assez de titres pour cette période. Votre historique remonte au {d} : essayez une période plus longue, ou écoutez un peu."
        }
        "From now on, each song you listen to counts, on this PC only. After a few songs, your time listened, top artists, songs and genres, the day and hour you listen most and your best streak will show here." => {
            "Dès maintenant, chaque titre écouté compte, sur ce PC uniquement. Après quelques titres, vous verrez ici votre temps d'écoute, vos artistes, titres et genres préférés, le jour et l'heure où vous écoutez le plus et votre meilleure série."
        }
        "Listening history" => "Historique d'écoute",
        "The songs you listen to, for your Recap and For you. It stays on this PC and is never sent anywhere." => {
            "Les titres que vous écoutez, pour votre récap et Pour vous. Il reste sur ce PC et n'est jamais envoyé nulle part."
        }
        "1 song kept" => "1 titre gardé",
        "{n} songs kept" => "{n} titres gardés",
        "Erase the listening history" => "Effacer l'historique d'écoute",
        "Erase" => "Effacer",
        "Erase for good?" => "Effacer pour de bon ?",
        "The listening history could not be erased: another program is using it." => {
            "L'historique d'écoute n'a pas pu être effacé : un autre programme l'utilise."
        }
        "Listening history erased" => "Historique d'écoute effacé",
        "Discoveries" => "Découvertes",
        "Some you love, some new" => "Vos favoris et des nouveautés",
        "New songs for you" => "Des nouveautés pour vous",
        "Refresh" => "Actualiser",
        "Updating…" => "Mise à jour…",
        "Getting to know your music… {a} of {b} songs" => "Découverte de vos goûts… {a} titres sur {b}",
        "Like songs or add them to a playlist: songs and mixes chosen for you will show here." => {
            "Aimez des titres ou ajoutez-les à une playlist : des titres et des mix choisis pour vous apparaîtront ici."
        }
        "Mix for you" => "Mix pour vous",
        "Save to my playlists" => "Enregistrer dans mes playlists",
        "Open the playlist" => "Ouvrir la playlist",
        "Saved to your playlists" => "Enregistrée dans vos playlists",
        "This mix has been renewed." => "Ce mix a été renouvelé.",
        "Suggestions for you" => "Suggestions pour vous",
        "Songs and mixes chosen from the genres of your playlists, on the Search page. The titles and artists of the songs of your playlists go to Apple's search to learn their genre, and YouTube Music gives the songs." => {
            "Des titres et des mix choisis selon les genres de vos playlists, sur la page Rechercher. Les titres et les artistes de vos playlists vont à la recherche d'Apple pour connaître leur genre, et YouTube Music donne les titres."
        }
        "Search" => "Rechercher",
        "Library" => "Bibliothèque",
        "Songs" => "Titres",
        "Albums" => "Albums",
        "Artists" => "Artistes",
        "Liked songs" => "Titres likés",
        "Downloads" => "Téléchargements",
        "Playlists" => "Playlists",
        "New playlist" => "Nouvelle playlist",
        "Import a playlist" => "Importer une playlist",
        "Import" => "Importer",
        "Settings" => "Réglages",
        "Good morning" => "Bonjour",
        "Good afternoon" => "Bon après-midi",
        "Good evening" => "Bonsoir",
        "Recently played" => "Écoutés récemment",
        "Recently added" => "Ajoutés récemment",
        "Your playlists" => "Vos playlists",
        "Made for you" => "Pour vous",
        "Start listening" => "Commencez à écouter",
        "Search for a song, an artist or an album, or import a playlist from Spotify, Apple Music, Deezer or SoundCloud." => {
            "Cherchez un titre, un artiste ou un album, ou importez une playlist de Spotify, Apple Music, Deezer ou SoundCloud."
        }
        "What do you want to listen to?" => "Que voulez-vous écouter ?",
        "On YouTube Music" => "Sur YouTube Music",
        "In your library" => "Dans votre bibliothèque",
        "Recent searches" => "Recherches récentes",
        "No results" => "Aucun résultat",
        "Searching…" => "Recherche…",
        "Play" => "Lecture",
        "Pause" => "Pause",
        "Shuffle" => "Aléatoire",
        "Repeat" => "Répéter",
        "Next" => "Suivant",
        "Previous" => "Précédent",
        "Lyrics" => "Paroles",
        "Queue" => "File d'attente",
        "Now playing" => "En cours",
        "Next up" => "À suivre",
        "Download" => "Télécharger",
        "Downloaded" => "Téléchargé",
        "Downloading…" => "Téléchargement…",
        "Download all" => "Tout télécharger",
        "Like" => "J'aime",
        "Play next" => "Lire ensuite",
        "Add to queue" => "Ajouter à la file",
        "Add to playlist" => "Ajouter à une playlist",
        "More playlists…" => "Autres playlists…",
        "Remove from playlist" => "Retirer de la playlist",
        "Go to album" => "Voir l'album",
        "Go to artist" => "Voir l'artiste",
        "Rename" => "Renommer",
        "Delete playlist" => "Supprimer la playlist",
        "Show in folder" => "Afficher dans le dossier",
        "Copy link" => "Copier le lien",
        "Song radio" => "Radio du titre",
        "{n} songs" => "{n} titres",
        "1 song" => "1 titre",
        "Playlist" => "Playlist",
        "Album" => "Album",
        "Artist" => "Artiste",
        "Title" => "Titre",
        "Duration" => "Durée",
        "No lyrics for this song." => "Pas de paroles pour ce titre.",
        "Looking for lyrics…" => "Recherche des paroles…",
        "Lyrics from {s}" => "Paroles : {s}",
        "Nothing is playing" => "Rien en cours",
        "The queue is empty." => "La file d'attente est vide.",
        "Reading the link…" => "Lecture du lien…",
        "Finding the songs on YouTube Music: {a} of {b}" => "Recherche des titres sur YouTube Music : {a} sur {b}",
        "Imported: {a} songs, {b} not found" => "Importée : {a} titres, {b} introuvables",
        "Imported: {a} songs" => "Importée : {a} titres",
        "This link gave {a} of the {b} songs of the playlist." => "Ce lien a donné {a} des {b} titres de la playlist.",
        "Import stopped." => "Import arrêté.",
        "Reading the playlist's page: {a} of {b} songs" => "Lecture de la page de la playlist : {a} titres sur {b}",
        "Import stopped: {n} songs kept in {name}." => "Import arrêté : {n} titres gardés dans {name}.",
        "Paste copied songs" => "Coller les titres copiés",
        // "Play on" (ui/devices.rs)
        "Play on" => "Lire sur",
        "Like Windows ({name})" => "Comme Windows ({name})",
        "Like Windows" => "Comme Windows",
        "Bluetooth, not connected" => "Bluetooth, non connectés",
        "Could not connect {name}" => "Impossible de connecter {name}",
        "Open Windows' Bluetooth settings" => "Ouvrir les paramètres Bluetooth de Windows",
        "Connecting to {name}…" => "Connexion à {name}…",
        "Connect {name}" => "Connecter {name}",
        "Other devices… (Windows)" => "Autres appareils… (Windows)",
        "The chosen output" => "La sortie choisie",
        "{name} is not there any more: the sound is back on Windows' output." => "{name} n'est plus là : le son repasse sur la sortie de Windows.",
        "The sound cannot be played: no output is available." => "Le son ne peut pas être joué : aucune sortie n'est disponible.",
        "Playing on {name}" => "Lecture sur {name}",
        "Link: every song" => "Lien : tous les titres",
        "Paste a link to a playlist, an album or a song from Spotify, Apple Music, Deezer, SoundCloud or YouTube." => {
            "Collez le lien d'une playlist, d'un album ou d'un titre de Spotify, Apple Music, Deezer, SoundCloud ou YouTube."
        }
        "Songs from Spotify" => "Titres de Spotify",
        "To get the missing songs: open the playlist in Spotify, press Ctrl+A then Ctrl+C, then click Paste copied songs." => {
            "Pour avoir les titres manquants : ouvrez la playlist dans Spotify, faites Ctrl+A puis Ctrl+C, puis cliquez sur Coller les titres copiés."
        }
        "No Spotify songs were copied. In Spotify, open the playlist, press Ctrl+A then Ctrl+C, and try again." => {
            "Aucun titre Spotify copié. Dans Spotify, ouvrez la playlist, faites Ctrl+A puis Ctrl+C, et réessayez."
        }
        "Spotify did not say how many songs this playlist has: some may be missing." => {
            "Spotify n'a pas dit combien de titres compte cette playlist : il en manque peut-être."
        }
        "Cancel" => "Annuler",
        "Close" => "Fermer",
        "Done" => "Terminé",
        "Create" => "Créer",
        "Save" => "Enregistrer",
        "Name" => "Nom",
        "My playlist #{n}" => "Ma playlist n°{n}",
        "Plume Music needs yt-dlp to play songs from YouTube and SoundCloud (a free tool, 20 MB, shared with Plume Web)." => {
            "Plume Music a besoin de yt-dlp pour lire les titres de YouTube et SoundCloud (un outil libre, 20 Mo, partagé avec Plume Web)."
        }
        "Install yt-dlp" => "Installer yt-dlp",
        "Installing…" => "Installation…",
        "Only download music you have the right to keep." => "Ne téléchargez que la musique que vous avez le droit de garder.",
        "Could not play this song: {s}" => "Impossible de lire ce titre : {s}",
        "Could not find this song." => "Titre introuvable.",
        "Added to {s}" => "Ajouté à {s}",
        "Added to the queue" => "Ajouté à la file",
        "Saved to Downloads" => "Enregistré dans Téléchargements",
        "Playlist created" => "Playlist créée",
        "Copied" => "Copié",
        "Scanning your music…" => "Analyse de votre musique…",
        // settings
        "Appearance" => "Apparence",
        "Theme" => "Thème",
        "System" => "Système",
        "Dark" => "Sombre",
        "Light" => "Clair",
        "Accent color" => "Couleur d'accent",
        "From the cover" => "Celle de la pochette",
        "Animated GIF" => "GIF animé",
        "Plain" => "Uni",
        "Choose a GIF…" => "Choisir un GIF…",
        "Also behind the whole window" => "Aussi derrière toute la fenêtre",
        "Animated album covers" => "Pochettes animées",
        "When Apple Music has a motion cover for the album (needs FFmpeg)." => "Quand Apple Music a une pochette animée pour l'album (nécessite FFmpeg).",
        "Reduce motion" => "Réduire les animations",
        "Playback" => "Lecture audio",
        "Crossfade" => "Fondu enchaîné",
        "Off" => "Désactivé",
        "Gapless playback" => "Lecture sans blanc",
        "Off: 2 seconds of silence between songs (not with a crossfade)." => "Désactivé : 2 secondes de silence entre les titres (pas avec un fondu enchaîné).",
        "File not found: {s}" => "Fichier introuvable : {s}",
        "Normalize volume" => "Normaliser le volume",
        "Every song plays at the same level, whether it comes from YouTube, SoundCloud or your files." => {
            "Tous les titres jouent au même niveau, qu'ils viennent de YouTube, de SoundCloud ou de vos fichiers."
        }
        "Autoplay" => "Lecture automatique",
        "When the queue ends, keep playing similar songs." => "À la fin de la file, continuer avec des titres similaires.",
        "Allow explicit songs" => "Autoriser les titres explicites",
        "Equalizer" => "Égaliseur",
        "Preset" => "Préréglage",
        "Preamp" => "Préampli",
        "Downloads and storage" => "Téléchargements et stockage",
        "Format" => "Format",
        "M4A (original, no loss)" => "M4A (original, sans perte)",
        "MP3 320 kbps (FFmpeg)" => "MP3 320 kbit/s (FFmpeg)",
        "Download folder" => "Dossier de téléchargement",
        "Change…" => "Changer…",
        "Music folders" => "Dossiers de musique",
        "Add a folder…" => "Ajouter un dossier…",
        "Rescan" => "Réanalyser",
        "Cache for streamed songs" => "Cache des titres écoutés",
        "Clear" => "Vider",
        "Lyrics size" => "Taille des paroles",
        "Small" => "Petite",
        "Medium" => "Moyenne",
        "Large" => "Grande",
        "Language" => "Langue",
        "Tools" => "Outils",
        "Installed" => "Installé",
        "The downloaded file is not the expected one, so nothing was installed" => "Le fichier téléchargé n'est pas celui attendu : rien n'a été installé",
        "yt-dlp could not be checked, so nothing was installed. Try again later." => {
            "yt-dlp n'a pas pu être vérifié : rien n'a été installé. Réessayez plus tard."
        }
        "Not installed" => "Non installé",
        "Install FFmpeg" => "Installer FFmpeg",
        "Keyboard shortcuts" => "Raccourcis clavier",
        "Sleep timer" => "Minuteur de mise en veille",
        "Stop in {n} min" => "Arrêt dans {n} min",
        "End of song" => "Fin du titre",
        "Notifications" => "Notifications",
        "Show the song in Windows' media overlay and use the media keys." => {
            "Afficher le titre dans le panneau multimédia de Windows et utiliser les touches multimédia."
        }
        "About" => "À propos",
        "Update" => "Mettre à jour",
        "Explicit" => "Explicite",
        "Matching…" => "Correspondance…",
        "Not found on YouTube Music" => "Introuvable sur YouTube Music",
        "Volume" => "Volume",
        "Full screen" => "Plein écran",
        "Stage: the music video and the words alone" => "Scène : le clip et les paroles seuls",
        "Stage" => "Scène",
        "Mini player" => "Mini lecteur",
        "Back" => "Retour",
        "Clear queue" => "Vider la file",
        "Radio" => "Radio",
        "Similar songs" => "Titres similaires",
        // the order of a playlist
        "Songs can be put in order in a playlist. Add these to one first." => {
            "Les titres se mettent dans l'ordre dans une playlist. Ajoutez d'abord ceux-ci à l'une d'elles."
        }
        "This list is sorted by itself. Songs can be put in order in a playlist." => {
            "Cette liste se trie toute seule. Les titres se mettent dans l'ordre dans une playlist."
        }
        "Move to top" => "Placer tout en haut",
        "Move to bottom" => "Placer tout en bas",
        "New order saved. Ctrl+Z to undo." => "Nouvel ordre enregistré. Ctrl+Z pour annuler.",
        "{s}: the last move is undone." => "{s} : le dernier déplacement est annulé.",
        "No move to undo." => "Aucun déplacement à annuler.",
        "Move the selected songs in their playlist" => "Déplacer les titres sélectionnés dans leur playlist",
        "Select all the songs" => "Sélectionner tous les titres",
        "Play the selected song" => "Lire le titre sélectionné",
        "Next / Previous" => "Suivant / Précédent",
        "Shuffle / Repeat" => "Aléatoire / Répéter",
        "This playlist was already here: it was updated." => "Cette playlist était déjà là : elle a été mise à jour.",
        "No new song." => "Aucun nouveau titre.",
        "New songs added at the end: {n}." => "Nouveaux titres ajoutés à la fin : {n}.",
        "Your order was kept." => "Votre ordre a été gardé.",
        // lyrics
        "Search again" => "Chercher à nouveau",
        "Other lyrics…" => "Autres paroles…",
        "Other lyrics" => "Autres paroles",
        "Import a .lrc file…" => "Importer un fichier .lrc…",
        "Lyrics imported" => "Paroles importées",
        "No lyrics in this file." => "Pas de paroles dans ce fichier.",
        "Reset the timing" => "Remettre le calage à zéro",
        "Back to automatic" => "Revenir au choix automatique",
        "No lyrics for this song" => "Pas de paroles pour ce titre",
        "No timed lyrics for this song" => "Pas de paroles synchronisées pour ce titre",
        "No lyrics" => "Pas de paroles",
        "Automatic" => "Automatique",
        "Nobody sings in this song." => "Personne ne chante dans ce titre.",
        "You chose no lyrics for this song." => "Vous avez choisi de ne pas mettre de paroles à ce titre.",
        "Could not look for lyrics. Check your connection." => "Impossible de chercher les paroles. Vérifiez votre connexion.",
        "a .lrc file next to the song" => "fichier .lrc à côté du titre",
        "the song's own tag" => "étiquette du fichier",
        "not timed" => "non minutées",
        "{n} s earlier" => "{n} s plus tôt",
        "{n} s later" => "{n} s plus tard",
        "Earlier" => "Plus tôt",
        "Later" => "Plus tard",
        "Timed" => "Minutées",
        "Not timed" => "Non minutées",
        "Nothing else was found." => "Rien d'autre n'a été trouvé.",
        // backgrounds that follow the music
        "Background" => "Fond",
        "Follows the music" => "Suit la musique",
        "Cover and its colors" => "Pochette et ses couleurs",
        "Cover" => "Pochette",
        "Bars" => "Barres",
        "Circle" => "Cercle",
        "Waves" => "Vagues",
        "Particles" => "Particules",
        "Aurora" => "Aurore",
        "Fluid" => "Fluide",
        "Silk" => "Soie",
        "Soft spectrum" => "Spectre doux",
        "Tide" => "Marée",
        // the lyrics over games
        "Soft shadow" => "Ombre douce",
        "Karaoke" => "Karaoké",
        "One line" => "Une ligne",
        "Light veil" => "Voile léger",
        "Column" => "Colonne",
        "Glass card" => "Carte en verre",
        "Lyrics over games" => "Paroles par-dessus les jeux",
        "Show the lyrics over games" => "Afficher les paroles par-dessus les jeux",
        "Another program uses Ctrl+Shift+L: use this switch, or close that program." => {
            "Un autre programme utilise Ctrl+Maj+L : utilisez cet interrupteur, ou fermez ce programme."
        }
        "Ctrl+Shift+L shows or hides them, from any game." => "Ctrl+Maj+L les affiche ou les cache, depuis n'importe quel jeu.",
        "Color of the line sung" => "Couleur de la ligne chantée",
        "Size of the words" => "Taille des mots",
        "Dark behind the words" => "Sombre derrière les mots",
        "0 %: only the words over the game." => "0 % : seulement les mots sur le jeu.",
        "Plume Music goes down to the taskbar" => "Plume Music descend dans la barre des tâches",
        "When the lyrics are shown over games." => "Quand les paroles s'affichent par-dessus les jeux.",
        "Place" => "Emplacement",
        "Move it and change its size on the screen." => "Le déplacer et changer sa taille à l'écran.",
        "Move and resize" => "Déplacer et redimensionner",
        "Drag to move, pull the corner to resize" => "Glisse pour déplacer, tire le coin pour la taille",
        "The lyrics will show here" => "Les paroles s'afficheront ici",
        "The line being sung lights up" => "La ligne chantée s'allume",
        "Drag it, pull the corner" => "Glisse-la, tire le coin",
        "Then press Done" => "Puis appuie sur Terminé",
        "These lyrics are not timed." => "Ces paroles ne sont pas minutées.",
        "Lyrics over games (Ctrl+Shift+L)" => "Paroles par-dessus les jeux (Ctrl+Maj+L)",
        "Hide the lyrics over games" => "Cacher les paroles par-dessus les jeux",
        "Sensitivity" => "Sensibilité",
        "Softness" => "Douceur",
        "Still while animations are reduced." => "Immobile tant que les animations sont réduites.",
        "Draws the sound that plays, in the colors of the cover." => "Dessine le son joué, dans les couleurs de la pochette.",
        // the Jam
        "Listen together" => "Écouter ensemble",
        "Start a Jam and send the link to your friends: everyone hears the same songs at the same moment, each from their own Plume Music." => {
            "Lancez une Jam et envoyez le lien à vos amis : tout le monde entend les mêmes chansons au même moment, chacun avec son Plume Music."
        }
        "Start a Jam" => "Lancer une Jam",
        "Join with a link" => "Rejoindre avec un lien",
        "Join a Jam" => "Rejoindre une Jam",
        "No sound goes from one PC to another: each one plays the song itself. A Jam ends by itself after 12 hours, and nothing of it is kept." => {
            "Aucun son ne passe d’un PC à l’autre : chacun joue la chanson lui-même. Une Jam se termine d’elle-même après 12 heures et rien n’en est gardé."
        }
        "Connecting…" => "Connexion…",
        "Your Jam is starting." => "Votre Jam se lance.",
        "Joining the Jam." => "Connexion à la Jam.",
        "In sync" => "Synchronisé",
        "Reconnecting…" => "Reconnexion…",
        "Reconnecting to the Jam…" => "Reconnexion à la Jam…",
        "No safe match for this song on this PC: you join in at the next one." => {
            "Pas de correspondance sûre pour ce titre sur ce PC : vous reprenez au suivant."
        }
        "Copy for Discord" => "Pour Discord",
        "1 person" => "1 personne",
        "{n} people" => "{n} personnes",
        "you" => "vous",
        "Host" => "Hôte",
        "Listening" => "Écoute",
        "Getting the song…" => "Récupère le titre…",
        "No safe match, waiting" => "Pas de titre sûr, attend",
        "Only I control the music" => "Je contrôle seul la musique",
        "Show the song on the link" => "Montrer le titre sur le lien",
        "Nobody new can come in" => "Personne d’autre ne peut entrer",
        "The host controls the music." => "L’hôte contrôle la musique.",
        "Everyone controls the music and the queue." => "Tout le monde contrôle la musique et la file.",
        "Leave" => "Quitter",
        "End for everyone" => "Terminer pour tous",
        "Leave the Jam" => "Quitter la Jam",
        "Make host" => "Nommer hôte",
        "Remove from the Jam" => "Retirer de la Jam",
        "The Jam server cannot be reached. Check your connection." => "Le serveur des Jams est injoignable. Vérifiez votre connexion.",
        "This Jam is over, or the link is wrong." => "Cette Jam est terminée, ou le lien est faux.",
        "This Jam is full (20 people)." => "Cette Jam est pleine (20 personnes).",
        "The host locked this Jam: nobody new can come in." => "L’hôte a verrouillé cette Jam : personne d’autre ne peut entrer.",
        "The host removed you from this Jam." => "L’hôte vous a retiré de cette Jam.",
        "Update Plume Music to join this Jam." => "Mettez Plume Music à jour pour rejoindre cette Jam.",
        "The host ended the Jam." => "L’hôte a terminé la Jam.",
        "The Jam ended: they last 12 hours at most." => "La Jam est terminée : elles durent 12 heures au plus.",
        "The Jam is over." => "La Jam est terminée.",
        "Try again" => "Réessayer",
        "This is not the link of a Jam." => "Ce n’est pas le lien d’une Jam.",
        "Only the host controls the music of this Jam." => "Seul l’hôte contrôle la musique de cette Jam.",
        "Your friends could not find this song: it has no artist." => "Vos amis ne pourraient pas trouver ce titre : il n’a pas d’artiste.",
        "The queue of the Jam is full (200 songs)." => "La file de la Jam est pleine (200 titres).",
        "Too fast: wait a moment." => "Trop vite : attendez un instant.",
        "Shuffle and repeat are off in a Jam." => "Pas d’aléatoire ni de répétition dans une Jam.",
        "**Listen with me on Plume Music**: the same songs, at the same moment.\n{link}" => {
            "**Écoute avec moi sur Plume Music** : les mêmes chansons, au même moment.\n{link}"
        }
        "The name your friends see:" => "Le nom que vos amis voient :",
        "Start" => "Lancer",
        "Continue" => "Continuer",
        "Join" => "Rejoindre",
        "Join this Jam?" => "Rejoindre cette Jam ?",
        "Paste the link a friend sent you:" => "Collez le lien envoyé par un ami :",
        "Your player follows the Jam until you leave it. Your own queue comes back after." => {
            "Votre lecteur suit la Jam jusqu’à ce que vous la quittiez. Votre file revient ensuite."
        }
        "Your name" => "Votre nom",
        "End the Jam for everyone?" => "Terminer la Jam pour tout le monde ?",
        "Everybody goes back to their own music." => "Chacun retrouve sa propre musique.",
        "Guest" => "Invité",
        "Your name in a Jam" => "Votre nom dans une Jam",
        "Change" => "Changer",
        "Show the song on Discord" => "Afficher le titre sur Discord",
        "On your Discord profile: the song, its artist and its cover, and a button to join while you are in a Jam." => {
            "Sur votre profil Discord : le titre, l'artiste et la pochette, et un bouton pour rejoindre pendant une Jam."
        }
        // the two buttons on the Discord profile (32 characters at most)
        "Join the Jam" => "Rejoindre la Jam",
        "Listen on Plume Music" => "Écouter sur Plume Music",
        "Version to prefer" => "Version à privilégier",
        "Searches and imports pick this version when both exist." => "Recherches et imports choisissent cette version quand les deux existent.",
        "No preference" => "Sans préférence",
        "Clean" => "Non explicite",
        "Replace in my playlists" => "Remplacer dans mes playlists",
        "Playlists and liked songs switch to that version; likes and plays follow." => {
            "Playlists et titres aimés passent à cette version ; j'aime et écoutes suivent."
        }
        "Replace" => "Remplacer",
        "Checking {a} of {b}…" => "Vérification {a} sur {b}…",
        "Stop" => "Arrêter",
        "Undo ({n})" => "Annuler ({n})",
        "Songs replaced: {n}" => "Titres remplacés : {n}",
        "Nothing to replace" => "Rien à remplacer",
        "Songs put back: {n}" => "Titres rétablis : {n}",
        "Choose a version to prefer first." => "Choisissez d'abord une version à privilégier.",
        "Cache" => "Cache",
        "Room for streamed songs" => "Place pour les titres en streaming",
        "{size} for {n} songs. Your downloads are never deleted." => "{size} pour {n} titres. Vos téléchargements restent.",
        "Measuring…" => "Mesure…",
        "Unlimited" => "Illimité",
        "Songs heard once" => "Titres écoutés une fois",
        "Deleted a few songs later. Current, next and previous stay." => "Supprimés quelques titres plus tard. En cours, suivant et précédent restent.",
        "Keep" => "Garder",
        "Right away" => "Aussitôt",
        "After {n} songs" => "Après {n} titres",
        "Often played from" => "Souvent écoutés dès",
        "From this many plays (or liked), a song stays while there is room." => "Dès ce nombre d'écoutes (ou aimé), un titre reste tant qu'il y a de la place.",
        "{n} plays" => "{n} écoutes",
        "Clear the cache" => "Vider le cache",
        "Deletes the streamed songs not in use. Downloads stay." => "Supprime les titres en streaming qui ne servent pas. Les téléchargements restent.",
        "{size} freed" => "{size} libérés",
        "Prevent clipping" => "Éviter la saturation",
        "Lowers the volume by as much as the curve rises: no distortion." => "Baisse le volume d'autant que la courbe monte : aucune distorsion.",
        "Reset" => "Réinitialiser",
        "Custom" => "Personnalisé",
        "Flat" => "Plat",
        "Bass boost" => "Renfort des basses",
        "Bass reducer" => "Moins de basses",
        "Treble boost" => "Renfort des aigus",
        "Vocal" => "Voix",
        "Loudness" => "Loudness",
        "Electronic" => "Électro",
        "Rock" => "Rock",
        "Hip-hop" => "Hip-hop",
        "Acoustic" => "Acoustique",
        "Classical" => "Classique",
        "Small speakers" => "Petites enceintes",
        "Late night" => "Tard le soir",
        "Lowered by {n} dB so it never clips." => "Baissé de {n} dB pour ne jamais saturer.",
        "Music video" => "Clip vidéo",
        "The official clip of the song, muted and in time with it. Without one: the cover." => {
            "Le clip officiel du titre, sans le son et synchronisé. Sans clip : la pochette."
        }
        "Music video quality (can use more performance)" => "Qualité du clip vidéo (peut demander plus de performance)",
        "Auto" => "Auto",
        "Liquid glass (uses more performance)" => "Verre liquide (demande plus de performance)",
        "Glass that bends and frosts the background, with springy movements." => {
            "Du verre qui courbe et dépolit l'arrière-plan, avec des mouvements élastiques."
        }
        "The glass stays still while animations are reduced." => "Le verre reste immobile tant que les animations sont réduites.",
        "Glass intensity" => "Intensité du verre",
        "Subtle" => "Subtil",
        "Strong" => "Fort",
        "Glass" => "Verre",
        // translating lyrics
        "Translate" => "Traduire",
        "Original" => "Original",
        "Translate the lyrics" => "Traduire les paroles",
        "Hide the translation" => "Masquer la traduction",
        "Translating…" => "Traduction…",
        "These lyrics are already in French." => "Ces paroles sont déjà en français.",
        "These lyrics are already in English." => "Ces paroles sont déjà en anglais.",
        "These lyrics are already in your language." => "Ces paroles sont déjà dans votre langue.",
        "Today's free translations are used up. Try again tomorrow, or add a DeepL key in Settings." => {
            "Les traductions gratuites du jour sont épuisées. Réessayez demain, ou ajoutez une clé DeepL dans les Réglages."
        }
        "Your DeepL key has no characters left this month. Remove it in Settings to use the free service." => {
            "Votre clé DeepL n'a plus de caractères ce mois-ci. Retirez-la dans les Réglages pour utiliser le service gratuit."
        }
        "DeepL refused the key. Check it in Settings." => "DeepL a refusé la clé. Vérifiez-la dans les Réglages.",
        "Could not translate. Check your connection and try again." => "Traduction impossible. Vérifiez votre connexion et réessayez.",
        "Lyrics translation" => "Traduction des paroles",
        "Free translation (MyMemory)" => "Traduction gratuite (MyMemory)",
        "Only when you click Translate. The song's words are sent, and MyMemory keeps them." => {
            "Seulement quand vous cliquez sur Traduire. Les paroles sont envoyées, et MyMemory les garde."
        }
        "Not in use" => "Non utilisée",
        "A few songs a day" => "Quelques titres par jour",
        "The song's words go to DeepL instead." => "Les paroles partent chez DeepL à la place.",
        "Optional. DeepL API Free: 500,000 characters a month. Copy your key, then Paste." => {
            "Facultatif. DeepL API Free : 500 000 caractères par mois. Copiez votre clé, puis Coller."
        }
        "Your DeepL key" => "Votre clé DeepL",
        "Paste" => "Coller",
        "Remove" => "Retirer",
        "DeepL key saved" => "Clé DeepL enregistrée",
        "Copy your DeepL key first, then click Paste." => "Copiez d'abord votre clé DeepL, puis cliquez sur Coller.",
        "These lyrics are already in Japanese." => "Ces paroles sont déjà en japonais.",
        "These lyrics are already in Chinese." => "Ces paroles sont déjà en chinois.",
        // lyrics in Latin letters (romanize.rs)
        "Latin letters" => "Lettres latines",
        "Show in Latin letters" => "Afficher en lettres latines",
        "Hide the Latin letters" => "Masquer les lettres latines",
        // the stage's shake
        "Letters shake on the bass" => "Les lettres tremblent sur les basses",
        "On the stage, when the bass is heavy." => "Sur la scène, quand les basses sont lourdes.",
        "Off while animations are reduced." => "Désactivé tant que les animations sont réduites.",
        "Soft" => "Doux",
        "Normal" => "Normal",
        // artists' pages, the radio after a search, the queue's order
        "Loading…" => "Chargement…",
        "Show all ({n})" => "Tout afficher ({n})",
        "Show less" => "Afficher moins",
        "1 song in your library" => "1 titre dans votre bibliothèque",
        "{n} songs in your library" => "{n} titres dans votre bibliothèque",
        "YouTube Music could not be reached. What your library holds is below." => "YouTube Music est injoignable. Voici ce que contient votre bibliothèque.",
        "This artist was not found on YouTube Music." => "Cet artiste est introuvable sur YouTube Music.",
        "Which artist do you mean?" => "De quel artiste s'agit-il ?",
        "YouTube Music has nothing more by this artist." => "YouTube Music n'a rien d'autre de cet artiste.",
        "Popular" => "Populaires",
        "Singles and EPs" => "Singles et EP",
        "Music videos" => "Clips vidéo",
        "Appears on" => "Apparaît sur",
        "Fans also like" => "Les fans aiment aussi",
        "Remove from the queue" => "Retirer de la file d'attente",
        "Finding songs like this one…" => "Recherche de titres similaires…",
        "Next: {s}" => "À suivre : {s}",
        "(file name)" => "(nom du fichier)",
        "Files with no title in their tags: {n}. The name of the file (without its extension) is sent as the title, marked below" => {
            "Fichiers sans titre dans leurs tags : {n}. Le nom du fichier (sans son extension) est envoyé comme titre, signalé ci-dessous"
        }
        "Your library could not be read (another program is using it). Changes will not be saved until Plume Music is restarted." => {
            "Votre bibliothèque n'a pas pu être lue (un autre programme l'utilise). Les changements ne seront pas enregistrés avant le redémarrage de Plume Music."
        }
        "The queue: pick a song (then Alt + ↑ / ↓ to move it, Delete to remove it)" => {
            "La file d'attente : choisir un titre (puis Alt + ↑ / ↓ pour le déplacer, Suppr pour le retirer)"
        }
        "The menu of the selected song (Go to artist…)" => "Le menu du titre sélectionné (Voir l'artiste…)",
        // the home's mixes made for the person and the community playlists
        "Around {a}" => "Autour de {a}",
        "Played a lot lately" => "Beaucoup écoutés ces temps-ci",
        "Not heard in a while" => "Pas écoutés depuis un moment",
        "New to you" => "Nouveau pour vous",
        "{g} you love" => "{g} que vous aimez",
        "With {a}" => "Avec {a}",
        "Their songs, and songs like them" => "Ses titres, et des titres proches",
        "The songs you come back to these days" => "Les titres auxquels vous revenez ces jours-ci",
        "Songs you loved, not played for a while" => "Des titres aimés, pas écoutés depuis un moment",
        "Songs you have never played, close to your taste" => "Des titres jamais écoutés, proches de vos goûts",
        "Your favourites of this genre" => "Vos préférés de ce genre",
        "Mixes made for you come after a few days of listening." => "Les mixes faits pour vous arrivent après quelques jours d'écoute.",
        "Share on Plume Music" => "Partager sur Plume Music",
        "Name: {s}" => "Nom : {s}",
        "Community playlists" => "Playlists de la communauté",
        "Community playlist" => "Playlist de la communauté",
        "by {s}" => "par {s}",
        "Finding {n} songs on YouTube Music…" => "Recherche de {n} titres sur YouTube Music…",
        "{n} songs were not found on YouTube Music." => "{n} titres n'ont pas été trouvés sur YouTube Music.",
        "Could not reach Plume's site. Check your connection and try again." => {
            "Impossible de joindre le site de Plume. Vérifiez votre connexion et réessayez."
        }
        "Too many playlists are being shared right now. Try again in a few minutes." => {
            "Trop de playlists sont partagées en ce moment. Réessayez dans quelques minutes."
        }
        "Sharing is switched off for now. Try again another day." => "Le partage est désactivé pour le moment. Réessayez un autre jour.",
        "Plume's site refused this playlist ({s})." => "Le site de Plume a refusé cette playlist ({s}).",
        "Plume's site could not pass it on. Try again later." => "Le site de Plume n'a pas pu la transmettre. Réessayez plus tard.",
        "A playlist needs at least 2 songs to be shared." => "Il faut au moins 2 titres pour partager une playlist.",
        "One share a minute: try again in {n} s." => "Un partage par minute : réessayez dans {n} s.",
        "This playlist is sent to the Plume team. If they like it, it appears in the Community playlists on everyone's home. What is sent:" => {
            "Cette playlist est envoyée à l'équipe Plume. Si elle lui plaît, elle apparaît dans les playlists de la communauté, sur l'accueil de tout le monde. Ce qui est envoyé :"
        }
        "{n} songs: title, artist, album, length and YouTube link" => "{n} titres : titre, artiste, album, durée et lien YouTube",
        "{n} songs that are only files on your PC: their title and artist only" => {
            "{n} titres qui ne sont que des fichiers sur votre PC : leur titre et leur artiste seulement"
        }
        "{n} songs are not sent (past 300, or without a title)" => "{n} titres ne sont pas envoyés (au-delà de 300, ou sans titre)",
        "Nothing else: no account, no file path, nothing about your PC." => "Rien d'autre : pas de compte, pas de chemin de fichier, rien sur votre PC.",
        "Sending…" => "Envoi…",
        "Sent. The Plume team looks at it before it appears on everyone's home." => {
            "Envoyée. L'équipe Plume la regarde avant qu'elle apparaisse sur l'accueil de tout le monde."
        }
        "A few words about it (optional)" => "Quelques mots sur elle (facultatif)",
        "Sign with a name (optional)" => "Signer d'un nom (facultatif)",
        "Send" => "Envoyer",
        "Open a playlist file (M3U8)…" => "Ouvrir un fichier de playlist (M3U8)…",
        "There is no playlist to read in this file." => "Il n'y a pas de playlist à lire dans ce fichier.",
        "None of the songs of this playlist file were found on this PC." => "Aucun titre de ce fichier de playlist n'a été trouvé sur ce PC.",
        "Save as a playlist file (M3U8)…" => "Enregistrer en fichier de playlist (M3U8)…",
        "Playlist file saved" => "Fichier de playlist enregistré",
        "Playlist file saved, without {n} songs that are not on this PC any more" => {
            "Fichier de playlist enregistré, sans {n} titres qui ne sont plus sur ce PC"
        }
        "The file could not be written there." => "Impossible d'écrire le fichier à cet endroit.",
        "Edit song info" => "Modifier les infos du titre",
        "Waiting for the connection…" => "En attente de la connexion…",
        "The file is read-only or open in another program: it was left as it was." => {
            "Le fichier est en lecture seule ou ouvert dans un autre programme : il est resté tel quel."
        }
        "The disk is full: the file was left as it was." => "Le disque est plein : le fichier est resté tel quel.",
        "The information of this kind of file cannot be changed." => "Les infos de ce type de fichier ne peuvent pas être modifiées.",
        "The change did not go well: the file was left as it was." => "La modification s'est mal passée : le fichier est resté tel quel.",
        "Choose a picture…" => "Choisir une image…",
        "This picture cannot be used (PNG, JPEG, GIF or BMP, 12 MB at most)." => "Cette image ne peut pas servir (PNG, JPEG, GIF ou BMP, 12 Mo au plus).",
        "Changed: {a} songs. Not changed: {b}." => "Titres modifiés : {a}. Non modifiés : {b}.",
        "Song info saved" => "Infos du titre enregistrées",
        "Written in the file itself: every player shows it." => "Écrit dans le fichier lui-même : tous les lecteurs l'affichent.",
        "Only what you change is written, in each of them." => "Seul ce que vous changez est écrit, dans chacun.",
        "Saving…" => "Enregistrement…",
        "Keep the picture" => "Garder l'image",
        "Remove the picture" => "Retirer l'image",
        "Year" => "Année",
        "Track number" => "Numéro de piste",
        "Several values" => "Plusieurs valeurs",
        "No connection: this song goes on as soon as it is back." => "Pas de connexion : ce titre reprend dès qu'elle revient.",
        "Several songs in a row could not be played: {s}" => "Plusieurs titres de suite n'ont pas pu être lus : {s}",
        "Songs added, renamed or deleted there show here by themselves." => "Les titres ajoutés, renommés ou supprimés là apparaissent ici tout seuls.",
        "This PC cannot read Opus songs: Windows' own decoder is missing." => "Ce PC ne peut pas lire les titres Opus : le décodeur de Windows est absent.",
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

    /// Japanese or Turkish say the total before the part: each value goes where its name is.
    #[test]
    fn a_translation_may_move_the_holes() {
        let en = "{a} of {b} songs";
        assert_eq!(by_name(en, en, &["3", "10"]), "3 of 10 songs");
        assert_eq!(by_name(en, "{b} 曲中 {a} 曲", &["3", "10"]), "10 曲中 3 曲");
        assert_eq!(by_name(en, "{b}: {a} / {b}", &["{b}", "10"]), "10: {b} / 10", "a value is never read as a hole");
        assert_eq!(by_name(en, "{a} {other}", &["3", "10"]), "3 ");
    }

    /// Every text with several values goes through `filled`.
    #[test]
    fn no_text_with_several_holes_is_filled_by_place() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files: Vec<_> = [dir.join("ui"), dir].iter().flat_map(|d| std::fs::read_dir(d).unwrap().flatten().map(|e| e.path())).collect();
        files.retain(|p| p.extension().is_some_and(|x| x == "rs"));
        assert!(files.len() > 40);
        for p in files {
            let s = std::fs::read_to_string(&p).unwrap();
            for t in s.split(concat!("fill(", "tr(\"")).skip(1).filter_map(|t| t.split('"').next()) {
                assert!(super::holes(t).count() < 2, "{}: {t}", p.display());
            }
        }
    }
}
