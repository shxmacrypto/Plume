//! The texts of the pages: written in English in the code (`tr("Today")`), their French here, one line each. The
//! other languages come from `tools/i18n/<code>/suite-pages.json` through the generated `i18n_more.rs`; a text
//! without a translation is shown in English.

use plume_ui::lang::Lang;

/// `en` in the language of the interface.
pub fn tr(en: &'static str) -> &'static str {
    if let Some(t) = super::i18n_more::tr(en) {
        return t;
    }
    if plume_ui::lang::current() != Lang::Fr {
        return en;
    }
    match en {
        // the tabs and the pages of Settings (ui.rs)
        "Apps" => "Applis",
        "Today" => "Aujourd'hui",
        "Settings" => "Réglages",
        "Appearance" => "Apparence",
        "Startup and shortcuts" => "Démarrage et raccourcis",
        "Move to another PC" => "Changer de PC",
        "Repair" => "Réparer",
        // Today (today.rs)
        "Just now" => "À l'instant",
        "Now" => "Maintenant",
        "{n} min ago" => "Il y a {n} min",
        "{n} h ago" => "Il y a {n} h",
        "Yesterday at {t}" => "Hier à {t}",
        "{n} days ago" => "Il y a {n} jours",
        "In {n} min" => "Dans {n} min",
        "In {n} h" => "Dans {n} h",
        "Today at {t}" => "Aujourd'hui à {t}",
        "Tomorrow at {t}" => "Demain à {t}",
        "In {n} days" => "Dans {n} jours",
        "Playing now" => "En cours de lecture",
        "Paused" => "En pause",
        "Last played" => "Dernière écoute",
        "Happening now, until {t}" => "En cours, jusqu'à {t}",
        "Happening now" => "En cours",
        "Today, all day" => "Aujourd'hui, toute la journée",
        "Tomorrow, all day" => "Demain, toute la journée",
        "Next event" => "Prochain événement",
        "Reminder" => "Rappel",
        "Backing up… {p}" => "Sauvegarde en cours… {p}",
        "Last backup failed" => "La dernière sauvegarde a échoué",
        "Last backup" => "Dernière sauvegarde",
        "next: {when}" => "prochaine : {when}",
        "Failed" => "Échec",
        "1 unread message" => "1 message non lu",
        "{n} unread messages" => "{n} messages non lus",
        "In your inboxes" => "Dans vos boîtes de réception",
        "Received" => "Reçu",
        "Received from {device}" => "Reçu de {device}",
        "A device" => "Un appareil",
        "Connected to this PC" => "Connecté à ce PC",
        "1 note not saved yet" => "1 note pas encore enregistrée",
        "{n} notes not saved yet" => "{n} notes pas encore enregistrées",
        "Kept safe until you save them" => "Gardées en lieu sûr jusqu'à leur enregistrement",
        "Exporting… {p}" => "Exportation… {p}",
        "Export failed" => "L'exportation a échoué",
        "Exported" => "Exportée",
        "Converting… {p}" => "Conversion… {p}",
        "{n} waiting" => "{n} en attente",
        "Conversion failed" => "La conversion a échoué",
        "Converted" => "Converti",
        "{size} free on {drive}" => "{size} libres sur {drive}",
        "Your system disk is almost full: Plume Clean can free space" => "Votre disque système est presque plein : Plume Clean peut libérer de la place",
        "Free space on the system disk" => "Espace libre sur le disque système",
        "Low space" => "Peu d'espace",
        "Updating Plume Suite" => "Mise à jour de Plume Suite",
        "Plume Suite {v} is available" => "Plume Suite {v} est disponible",
        "Open Apps to update everything at once" => "Ouvrez Applis pour tout mettre à jour d'un coup",
        "Downloading… {p}" => "Téléchargement… {p}",
        "Everything is up to date" => "Tout est à jour",
        "Nothing to report. Open an app and it will show here." => "Rien à signaler. Ouvrez une appli et elle apparaîtra ici.",
        "Coming up" => "À venir",
        "Earlier" => "Plus tôt",
        "Good to know" => "Bon à savoir",
        "Read on this PC only. Each app shows here what it is doing; no account, nothing goes online." => {
            "Lu sur ce PC uniquement. Chaque appli montre ici ce qu'elle fait ; aucun compte, rien ne part en ligne."
        }
        // Appearance (look.rs)
        "Applied here at once, and in the other Plume apps the next time they open." => {
            "S'applique ici tout de suite, et dans les autres applis Plume à leur prochaine ouverture."
        }
        "Theme" => "Thème",
        "Glass" => "Verre",
        "Glass in every app" => "Du verre dans toutes les applis",
        "Feather at startup" => "Plume au démarrage",
        "A feather appears for a moment in the middle of the screen when Plume Suite starts." => {
            "Une plume apparaît un instant au milieu de l'écran quand Plume Suite démarre."
        }
        "Show the feather" => "Afficher la plume",
        "Panes of frosted glass over a soft background in each app's colour, in every Plume app. It asks a little more of the graphics card." => {
            "Des panneaux de verre dépoli sur un fond doux à la couleur de chaque appli, dans toutes les applis Plume. Cela demande un peu plus à la carte graphique."
        }
        "Like Windows" => "Comme Windows",
        "Light" => "Clair",
        "Dark" => "Sombre",
        "Accent colour" => "Couleur d'accent",
        "Buttons, switches and what is chosen take this colour. Plume's default keeps each app's own colour." => {
            "Les boutons, les interrupteurs et ce qui est choisi prennent cette couleur. Celle de Plume garde la couleur propre à chaque appli."
        }
        "Plume's default" => "Celle de Plume",
        "Blue" => "Bleu",
        "Purple" => "Violet",
        "Pink" => "Rose",
        "Red" => "Rouge",
        "Orange" => "Orange",
        "Indigo" => "Indigo",
        "Graphite" => "Graphite",
        "Amber" => "Ambre",
        "Green" => "Vert",
        "Teal" => "Bleu canard",
        "Size of text and interface" => "Taille du texte et de l'interface",
        "Makes everything bigger or smaller in every Plume app, on top of Windows' display scale." => {
            "Agrandit ou réduit tout dans chaque appli Plume, en plus de l'échelle d'affichage de Windows."
        }
        "{n}%" => "{n} %",
        "Preview" => "Aperçu",
        "Your Plume apps" => "Vos applis Plume",
        "Titles, text, buttons and switches will look like this." => "Les titres, les textes, les boutons et les interrupteurs ressembleront à ceci.",
        "Open" => "Ouvrir",
        "This is only a preview." => "Ce n'est qu'un aperçu.",
        "Back to the defaults" => "Revenir aux réglages par défaut",
        // Startup and shortcuts (autostart.rs)
        "Starts with Windows" => "Démarre avec Windows",
        "Choose which apps start when you sign in to Windows; what you turn off in Windows' settings shows as off here too." => {
            "Choisissez les applis qui démarrent à l'ouverture de votre session Windows ; ce que vous désactivez dans les paramètres de Windows apparaît aussi désactivé ici."
        }
        "Shows what is new after an update, and tells you when one is out." => "Montre les nouveautés après une mise à jour, et prévient quand il y en a une.",
        "Gives Win+E to Plume FEx while folders open in it. Change it in Plume FEx." => {
            "Donne Win+E à Plume FEx tant que les dossiers s'ouvrent dans celui-ci. Se change dans Plume FEx."
        }
        "Lets your phone reach this PC as soon as Windows starts." => "Votre téléphone peut joindre ce PC dès le démarrage de Windows.",
        "Waits near the clock for its shortcut." => "Attend son raccourci près de l'horloge.",
        "Waits near the clock, locked, so auto-type works." => "Attend près de l'horloge, verrouillé, pour que la saisie automatique marche.",
        "Waits for a game, to keep its last moments in memory." => "Attend un jeu, pour garder ses derniers instants en mémoire.",
        "Runs scheduled backups without opening its window." => "Fait les sauvegardes prévues sans ouvrir sa fenêtre.",
        "Keeps what you copy from the moment Windows starts." => "Garde ce que vous copiez dès le démarrage de Windows.",
        "Shows reminders even when its window is closed." => "Montre les rappels même quand sa fenêtre est fermée.",
        "Opens your sticky pads when you sign in." => "Ouvre vos notes autocollantes à l'ouverture de session.",
        "Opens its window when you sign in." => "Ouvre sa fenêtre à l'ouverture de session.",
        "Turned on" => "Activé",
        "Turned off" => "Désactivé",
        "Keyboard shortcuts that work everywhere" => "Raccourcis clavier qui marchent partout",
        "They work even when the app's window is not in front. Each app keeps its own: change them in the app." => {
            "Ils marchent même quand la fenêtre de l'appli n'est pas devant. Chaque appli garde les siens : changez-les dans l'appli."
        }
        "{app}: {what}" => "{app} : {what}",
        "Opens Plume FEx instead of File Explorer" => "Ouvre Plume FEx à la place de l'Explorateur de fichiers",
        "Shows or hides the lyrics over games" => "Montre ou cache les paroles par-dessus les jeux",
        "Opens the search box" => "Ouvre la zone de recherche",
        "Types the password of the app in front" => "Tape le mot de passe de l'appli qui est devant",
        "Opens the clipboard history" => "Ouvre l'historique du presse-papiers",
        "Captures an area of the screen" => "Capture une zone de l'écran",
        // (Plume Snap's own words, apps/snap/src/i18n.rs)
        "Capture with Print Screen" => "Capturer avec Impr. écran",
        "Capture a window" => "Capturer une fenêtre",
        "Capture the whole screen" => "Capturer tout l'écran",
        "Same area again" => "La même zone",
        "Read text" => "Lire du texte",
        "Pick a colour" => "Prélever une couleur",
        "Record the screen" => "Filmer l'écran",
        "Saves the last moments of the game" => "Enregistre les derniers instants du jeu",
        "Makes a new sticky pad" => "Crée une nouvelle note autocollante",
        "Conflict" => "Conflit",
        "{apps} uses the same keys. Only the first app opened gets them." => "{apps} utilise les mêmes touches. Seule la première appli ouverte les obtient.",
        "Taken by Windows" => "Pris par Windows",
        "Windows keeps these keys for itself, so the app does not get them." => "Windows garde ces touches pour lui : l'appli ne les obtient pas.",
        "Replaces Windows" => "Remplace Windows",
        "Used instead of Windows' own shortcut, on purpose." => "Utilisé à la place du raccourci de Windows, exprès.",
        "Not in use: turned off in {app}." => "Pas utilisé : désactivé dans {app}.",
        "Fixed keys" => "Touches fixes",
        "This shortcut can't be changed." => "Ce raccourci ne peut pas être changé.",
        "Change keys" => "Changer les touches",
        "Couldn't open {app}." => "Impossible d'ouvrir {app}.",
        "Couldn't change it." => "Impossible de le changer.",
        "{app} now starts with Windows." => "{app} démarre maintenant avec Windows.",
        "{app} no longer starts with Windows." => "{app} ne démarre plus avec Windows.",
        "Nothing starts by itself" => "Rien ne démarre tout seul",
        "None of the apps you have installed starts with Windows or has a shortcut that works everywhere. Launcher, Clipboard, Passwords, Notepad and a few others do." => {
            "Aucune des applis installées ne démarre avec Windows ni n'a de raccourci qui marche partout. Launcher, Clipboard, Passwords, Notepad et quelques autres le font."
        }
        // the menu of an app's card (card_menu.rs)
        "Add to desktop" => "Ajouter au bureau",
        "Remove from desktop" => "Retirer du bureau",
        "Start with Windows" => "Démarrer avec Windows",
        "Open its data folder" => "Ouvrir son dossier de données",
        "{app} is on the desktop." => "{app} est sur le bureau.",
        "{app} is no longer on the desktop." => "{app} n'est plus sur le bureau.",
        "Couldn't change the desktop shortcut." => "Impossible de changer le raccourci du bureau.",
        "{app} has not saved anything yet." => "{app} n'a encore rien enregistré.",
        "The data folder of {app} is open." => "Le dossier de données de {app} est ouvert.",
        // Move to another PC (moving.rs)
        "{n} KB" => "{n} Ko",
        "{n} MB" => "{n} Mo",
        "{n} GB" => "{n} Go",
        "Something went wrong: {e}" => "Quelque chose n'a pas marché : {e}",
        "Cancelled." => "Annulé.",
        "This is not a Plume file." => "Ce n'est pas un fichier Plume.",
        "This file is damaged: it cannot be restored." => "Ce fichier est abîmé : il ne peut pas être restauré.",
        "This file was made by a newer Plume. Update Plume first, then open it again." => {
            "Ce fichier vient d'une version plus récente de Plume. Mettez d'abord Plume à jour, puis ouvrez-le de nouveau."
        }
        "This file is protected by a password." => "Ce fichier est protégé par un mot de passe.",
        "Wrong password, or the file is damaged." => "Mauvais mot de passe, ou fichier abîmé.",
        "version {v} is not ready to download yet. Try again in a few minutes" => {
            "la version {v} n'est pas encore prête au téléchargement. Réessayez dans quelques minutes"
        }
        "Not enough free space on this disk: restoring needs {size}. Nothing was changed." => {
            "Pas assez d'espace libre sur ce disque : la restauration a besoin de {size}. Rien n'a été changé."
        }
        "Also installs browser extensions in Plume Web ({n}) and its settings (search engine, proxy, secure DNS). An extension can read every website you visit: restore Plume Web only from a file you made yourself." => {
            "Installe aussi des extensions de navigateur dans Plume Web ({n}) et ses réglages (moteur de recherche, proxy, DNS sécurisé). Une extension peut lire tous les sites que vous visitez : ne restaurez Plume Web qu'à partir d'un fichier fait par vous."
        }
        "Password" => "Mot de passe",
        "Choose a password of at least {n} characters." => "Choisissez un mot de passe d'au moins {n} caractères.",
        "Save the Plume file" => "Enregistrer le fichier Plume",
        "Plume file" => "Fichier Plume",
        "Saved." => "Enregistré.",
        "Saved {n} apps ({size}) to {path}." => "{n} applis enregistrées ({size}) dans {path}.",
        "Choose a Plume file" => "Choisir un fichier Plume",
        "{app}: not installed on this PC. Install it to use it." => "{app} : pas installée sur ce PC. Installez-la pour vous en servir.",
        "Restored {n} apps." => "{n} applis restaurées.",
        "Restored." => "Restauré.",
        "The last restore was undone." => "La dernière restauration est annulée.",
        "The last restore was undone: your earlier data is back." => "La dernière restauration est annulée : vos données d'avant sont revenues.",
        "The kept copy was deleted." => "La copie gardée a été supprimée.",
        "Cancel" => "Annuler",
        "Show" => "Afficher",
        "Save everything to one file" => "Tout enregistrer dans un fichier",
        "The settings and data of your Plume apps, in one file you can take to another PC or keep for after reinstalling Windows." => {
            "Les réglages et les données de vos applis Plume, dans un seul fichier à emporter sur un autre PC ou à garder pour après une réinstallation de Windows."
        }
        "Looking at what each app keeps…" => "Recherche de ce que garde chaque appli…",
        "No Plume app has data to save on this PC yet." => "Aucune appli Plume n'a encore de données à enregistrer sur ce PC.",
        "Total: {size}" => "Total : {size}",
        "Protect with a password" => "Protéger par un mot de passe",
        "The file is encrypted (AES-256). Without this password nobody can open it, not even you: write it down." => {
            "Le fichier est chiffré (AES-256). Sans ce mot de passe, personne ne peut l'ouvrir, pas même vous : notez-le."
        }
        "The file is not encrypted: keep it somewhere safe. The passwords vault inside stays locked by its own master password." => {
            "Le fichier n'est pas chiffré : gardez-le en lieu sûr. Le coffre de mots de passe qu'il contient reste verrouillé par son propre mot de passe maître."
        }
        "Saving…" => "Enregistrement…",
        "Save to a file…" => "Enregistrer dans un fichier…",
        "Bring it back" => "Tout récupérer",
        "Open a file saved here or on another PC, choose the apps, and their data comes back. What it replaces is kept aside, so you can undo it." => {
            "Ouvrez un fichier enregistré ici ou sur un autre PC, choisissez les applis, et leurs données reviennent. Ce qui est remplacé est mis de côté : vous pouvez annuler."
        }
        "Opening…" => "Ouverture…",
        "Close" => "Fermer",
        // the result of an update, app after app (outcome.rs)
        "Updated: {apps}." => "Mises à jour : {apps}.",
        "Not updated: {apps}." => "Pas mises à jour : {apps}.",
        "They keep the version they had, and still work." => "Elles gardent la version qu'elles avaient et marchent toujours.",
        "another program is using it" => "un autre programme l'utilise",
        "not enough free space on the disk" => "pas assez de place libre sur le disque",
        "the installer is damaged" => "le programme d'installation est abîmé",
        "Windows refused" => "Windows a refusé",
        "another installer is running" => "une autre installation est en cours",
        "The last update was interrupted." => "La dernière mise à jour a été interrompue.",
        "Your apps still work. Finishing it gives each one its new version, without a download." => {
            "Vos applis marchent toujours. La terminer donne à chacune sa nouvelle version, sans téléchargement."
        }
        "Finish the update" => "Terminer la mise à jour",
        // the weekly copy of the settings, and updates without a click
        "A copy of your settings every week" => "Une copie de vos réglages chaque semaine",
        "Kept on this PC only, the last 4. It holds the settings of your apps (not Plume Web's nor Plume Viewer's), without passwords, messages or files." => {
            "Gardée sur ce PC seulement, les 4 dernières. Elle contient les réglages de vos applis (sauf ceux de Plume Web et de Plume Viewer), sans mots de passe, messages ni fichiers."
        }
        "Save my settings every week" => "Enregistrer mes réglages chaque semaine",
        "Open a copy to bring its settings back:" => "Ouvrez une copie pour retrouver ses réglages :",
        "Its settings only" => "Ses réglages seulement",
        "Install updates by itself" => "Installer les mises à jour toute seule",
        "When Windows starts and no Plume app is open. Each update is checked before it is installed. Turned off, Plume Suite only tells you about it." => {
            "Au démarrage de Windows, quand aucune appli Plume n'est ouverte. Chaque mise à jour est vérifiée avant d'être installée. Désactivé, Plume Suite vous prévient seulement."
        }
        "From {pc}, {date}, Plume {version}." => "Depuis {pc}, le {date}, Plume {version}.",
        "Protected by a password." => "Protégé par un mot de passe.",
        "Not installed on this PC: its data is restored anyway. Install it to use it." => {
            "Pas installée sur ce PC : ses données sont restaurées quand même. Installez-la pour vous en servir."
        }
        "Undoing…" => "Annulation…",
        "Restore from a file…" => "Restaurer depuis un fichier…",
        "Restoring…" => "Restauration…",
        "Close {apps} first: their data cannot be replaced while they are open." => {
            "Fermez d'abord {apps} : leurs données ne peuvent pas être remplacées tant qu'elles sont ouvertes."
        }
        "Close {apps} first: their data cannot be saved while they are open." => {
            "Fermez d'abord {apps} : leurs données ne peuvent pas être enregistrées tant qu'elles sont ouvertes."
        }
        "Waiting for them to close… it goes on by itself." => "En attente de leur fermeture… la suite se fait toute seule.",
        "Wait for them to close" => "Attendre leur fermeture",
        "Restore" => "Restaurer",
        "Undo the last restore" => "Annuler la dernière restauration",
        "What the last restore replaced is kept next to the apps' folders, in {path}." => {
            "Ce que la dernière restauration a remplacé est gardé à côté des dossiers des applis, dans {path}."
        }
        "Copies kept by earlier restores are in {path}." => "Les copies gardées par les restaurations précédentes sont dans {path}.",
        "Folders: {list} ({size})." => "Dossiers : {list} ({size}).",
        "The last restore replaced nothing: undoing it removes the data it brought." => {
            "La dernière restauration n'a rien remplacé : l'annuler retire les données qu'elle a apportées."
        }
        "Delete the kept copy" => "Supprimer la copie gardée",
        "Changing PC or reinstalling Windows? Save the settings and data of every Plume app in one file, then bring them back on the new PC." => {
            "Vous changez de PC ou réinstallez Windows ? Enregistrez les réglages et les données de toutes les applis Plume dans un fichier, puis récupérez-les sur le nouveau PC."
        }
        "The last restore was interrupted. Undo it to get your earlier data back, or restore the file again." => {
            "La dernière restauration a été interrompue. Annulez-la pour retrouver vos données d'avant, ou restaurez à nouveau le fichier."
        }
        "Undo the last restore?" => "Annuler la dernière restauration ?",
        "The data it brought is removed and your earlier data is put back. The apps concerned must be closed." => {
            "Les données qu'elle a apportées sont retirées et vos données d'avant sont remises. Les applis concernées doivent être fermées."
        }
        "Undo" => "Annuler",
        "Delete the kept copy?" => "Supprimer la copie gardée ?",
        "The last restore can no longer be undone. This cannot be undone." => "La dernière restauration ne pourra plus être annulée. C'est définitif.",
        "Delete" => "Supprimer",
        // what each app keeps (moving_core.rs)
        "Favourites, history, open tabs, reading list, notes, extensions, settings, and the passwords vault (still locked by its master password)" => {
            "Favoris, historique, onglets ouverts, liste de lecture, notes, extensions, réglages, et le coffre de mots de passe (toujours verrouillé par son mot de passe maître)"
        }
        "Pinned folders, recent places, saved servers and settings" => "Dossiers épinglés, emplacements récents, serveurs enregistrés et réglages",
        "Your accounts (without their passwords), signatures and settings" => "Vos comptes (sans leurs mots de passe), signatures et réglages",
        "Your settings, shortcuts included" => "Vos réglages, raccourcis compris",
        "Your settings, shortcuts included, and your favourites" => "Vos réglages, raccourcis compris, et vos favoris",
        "Not your captures: the saved ones are in your Pictures folder, the others stay on this PC" => {
            "Pas vos captures : celles que vous avez enregistrées sont dans votre dossier Images, les autres restent sur ce PC"
        }
        "Not your clips: they are ordinary videos in your Videos folder, copy them yourself" => {
            "Pas vos clips : ce sont des vidéos ordinaires dans votre dossier Vidéos, copiez-les vous-même"
        }
        "Your settings" => "Vos réglages",
        "Not its settings: they stay with this PC's Viewer ID" => "Pas ses réglages : ils restent avec l'identifiant Viewer de ce PC",
        "Your playlists, likes, play history, kept lyrics and settings" => "Vos playlists, j'aime, historique d'écoute, paroles gardées et réglages",
        "What you pick most, and settings" => "Ce que vous choisissez le plus, et les réglages",
        "Your vault, copied as it is (still locked by its master password), and settings" => {
            "Votre coffre, copié tel quel (toujours verrouillé par son mot de passe maître), et les réglages"
        }
        "Favourites, where each video stopped, and settings" => "Favoris, où chaque vidéo s'est arrêtée, et réglages",
        "Your backup plans and settings" => "Vos plans de sauvegarde et réglages",
        "Your settings, and the clipboard history with its pinned items and snippets when it is not encrypted" => {
            "Vos réglages, et l'historique du presse-papiers avec ses éléments épinglés et ses extraits quand il n'est pas chiffré"
        }
        "The language and look shared by every app" => "La langue et l'apparence communes à toutes les applis",
        "Not the website caches, nor the daily background picture" => "Pas les caches des sites, ni l'image de fond du jour",
        "Not the search index (it is built again)" => "Pas l'index de recherche (il est refait)",
        "Not the messages kept on this PC (they come back from the mail server)" => "Pas les messages gardés sur ce PC (ils reviennent du serveur de courrier)",
        "Not the songs kept for offline listening, nor the covers (fetched again)" => {
            "Pas les titres gardés pour l'écoute hors connexion, ni les pochettes (téléchargées de nouveau)"
        }
        "Not the file index (it is built again)" => "Pas l'index des fichiers (il est refait)",
        "Not the thumbnails and the list of files (made again)" => "Pas les miniatures ni la liste des fichiers (refaites)",
        "Not the backups themselves: they stay where they were made" => "Pas les sauvegardes elles-mêmes : elles restent là où elles ont été faites",
        "Not the snapshots, the undo list nor the graphics profiles: they describe this PC only" => {
            "Pas les instantanés, la liste d'annulation ni les profils graphiques : ils ne décrivent que ce PC"
        }
        "Website sign-ins and cookies are locked by Windows to this PC: you will sign in to websites again. Windows Hello unlock must be turned on again." => {
            "Les connexions aux sites et les cookies sont verrouillés par Windows sur ce PC : vous vous reconnecterez aux sites. Le déverrouillage par Windows Hello sera à réactiver."
        }
        "This PC's Viewer ID and permanent password stay with it: the new PC gets its own ID, and you set a permanent password again." => {
            "L'identifiant Viewer de ce PC et son mot de passe permanent restent avec lui : le nouveau PC reçoit son propre identifiant, et vous choisirez de nouveau un mot de passe permanent."
        }
        "Windows Hello unlock stays with this PC: turn it on again on the new one." => {
            "Le déverrouillage par Windows Hello reste lié à ce PC : réactivez-le sur le nouveau."
        }
        "The encrypted clipboard history, with its pinned items and snippets, is locked by Windows to this PC: it stays there." => {
            "L'historique chiffré du presse-papiers, avec ses éléments épinglés et ses extraits, est verrouillé par Windows sur ce PC : il y reste."
        }
        "Passwords and sign-ins are kept by Windows on the old PC: you will sign in to your mail accounts again." => {
            "Les mots de passe et les connexions sont gardés par Windows sur l'ancien PC : vous vous reconnecterez à vos comptes de courrier."
        }
        "Also the messages kept on this PC" => "Aussi les messages gardés sur ce PC",
        "Also the songs kept for offline listening" => "Aussi les titres gardés pour l'écoute hors connexion",
        "Trusted devices, transfer history and settings" => "Appareils de confiance, historique des transferts et réglages",
        "Your signature, where you stopped in each file, and settings" => "Votre signature, où vous vous êtes arrêté dans chaque fichier, et les réglages",
        "Your calendars, events, subscriptions and settings" => "Vos agendas, événements, abonnements et réglages",
        "Your settings and last choices" => "Vos réglages et derniers choix",
        "Open tabs, sticky notes and settings" => "Onglets ouverts, notes adhésives et réglages",
        "Your settings and recent projects" => "Vos réglages et projets récents",
        "Your settings and recent files" => "Vos réglages et fichiers récents",
        // Repair (repair.rs)
        "Check and repair" => "Vérifier et réparer",
        "Plume compares the files of each app with the installer it keeps on this PC. Nothing changes until you click Repair, and your data is never touched." => {
            "Plume compare les fichiers de chaque appli avec l'installeur qu'il garde sur ce PC. Rien ne change avant que vous cliquiez sur Réparer, et vos données ne sont jamais touchées."
        }
        "Checking…" => "Vérification…",
        "Everything is fine" => "Tout va bien",
        "1 problem found" => "1 problème trouvé",
        "{n} problems found" => "{n} problèmes trouvés",
        "Checked in {s} s" => "Vérifié en {s} s",
        "Check again" => "Vérifier de nouveau",
        "Repair everything" => "Tout réparer",
        "Repairing…" => "Réparation…",
        "Repaired." => "Réparé.",
        "Repaired. Plume Suite uses its repaired program the next time it opens." => {
            "Réparé. Plume Suite utilisera son programme réparé à sa prochaine ouverture."
        }
        "The kept installer cannot repair anything: download it again." => "L'installeur gardé ne peut rien réparer : téléchargez-le de nouveau.",
        "The repair did not work ({e})." => "La réparation n'a pas marché ({e}).",
        "Wait until the current installation is over." => "Attendez la fin de l'installation en cours.",
        "{app} is open\n\nClose it, then repair it." => "{app} est ouvert\n\nFermez-le, puis réparez-le.",
        "Repair now" => "Réparer maintenant",
        "Kept installer" => "Installeur gardé",
        "Shared font" => "Police commune",
        "Entry in Settings › Apps" => "Entrée dans Paramètres › Applications",
        "Start menu shortcuts" => "Raccourcis du menu Démarrer",
        "Not checked in a test setup" => "Pas vérifié dans une installation d'essai",
        "Cannot be checked without the kept installer" => "Impossible à vérifier sans l'installeur gardé",
        "Replaced by another build, not damaged: {file}" => "Remplacé par une autre version, pas abîmé : {file}",
        "Missing from this PC" => "Absent de ce PC",
        "Not up to date" => "Pas à jour",
        "A shortcut is missing: {file}" => "Un raccourci manque : {file}",
        "A file is missing: {file}" => "Un fichier manque : {file}",
        "A file is different: {file}" => "Un fichier est différent : {file}",
        "Version {v}, intact" => "Version {v}, intact",
        "Damaged: it cannot be used" => "Abîmé : il ne peut pas servir",
        "Version {v}: too old to check the apps" => "Version {v} : trop ancien pour vérifier les applis",
        "Version {v}, but Plume Suite is version {w}" => "Version {v}, mais Plume Suite est en version {w}",
        "Download it again" => "Le télécharger de nouveau",
        "Downloading the installer…" => "Téléchargement de l'installeur…",
        "Downloading the installer… {p} %" => "Téléchargement de l'installeur… {p} %",
        "The installer of version {v} was downloaded and checked." => "L'installeur de la version {v} a été téléchargé et vérifié.",
        "Could not download the installer: {e}" => "Impossible de télécharger l'installeur : {e}",
        "Version before" => "Version précédente",
        "Version before: {v}" => "Version précédente : {v}",
        "If something stopped working after the last update, go back to it. The apps go back, your data stays." => {
            "Si quelque chose ne marche plus depuis la dernière mise à jour, revenez-y. Les applis reviennent en arrière, vos données restent."
        }
        "No version before is kept on this PC." => "Aucune version précédente n'est gardée sur ce PC.",
        "When Plume installs an update, it keeps the installer of the version before, so you can go back to it." => {
            "Quand Plume installe une mise à jour, il garde l'installeur de la version précédente, pour que vous puissiez y revenir."
        }
        "The copy of version {v} changed since it was kept, so it will not be used." => {
            "La copie de la version {v} a changé depuis qu'elle a été gardée : elle ne servira pas."
        }
        "The copy of version {v} changed since it was kept, so it was not run." => {
            "La copie de la version {v} a changé depuis qu'elle a été gardée : elle n'a pas été lancée."
        }
        "Go back to {v}" => "Revenir à la {v}",
        "Go back to version {v}?\n\nEvery Plume app goes back to the version it had in Plume Suite {v}, and Plume Suite restarts. Your data stays on this PC. What version {w} wrote is normally still read by version {v}, but this is not guaranteed.\n\nVersion {w} is then skipped, as with \"Skip this version\": it does not open by itself again, but the update button still offers it, and any newer version is offered as usual." => {
            "Revenir à la version {v} ?\n\nChaque appli Plume revient à la version qu'elle avait dans Plume Suite {v}, et Plume Suite redémarre. Vos données restent sur ce PC. Ce que la version {w} a écrit est en principe encore lu par la version {v}, mais ce n'est pas garanti.\n\nLa version {w} est alors ignorée, comme avec « Ignorer cette version » : elle ne s'ouvre plus d'elle-même, mais le bouton de mise à jour la propose toujours, et toute version plus récente est proposée comme d'habitude."
        }
        "Going back…" => "Retour en arrière…",
        "Back to version {v}." => "Revenu à la version {v}.",
        "Could not go back: {e}" => "Impossible de revenir en arrière : {e}",
        // the first-launch screen (welcome.rs)
        "Welcome to Plume Suite" => "Bienvenue dans Plume Suite",
        "Choose your language and how Plume looks. You can change all of this later in Settings." => {
            "Choisissez votre langue et l'apparence de Plume. Vous pourrez tout changer plus tard dans Réglages."
        }
        "Language" => "Langue",
        "Frosted glass over a soft coloured background, in every Plume app." => "Du verre dépoli sur un fond doux et coloré, dans toutes les applis Plume.",
        "Get started" => "Commencer",
        // Report a problem (repair.rs, report.rs)
        "Report a problem" => "Signaler un problème",
        "Prepares a report about this PC and your Plume apps, or a suggestion, for the Plume team's Discord. You see all of it first; it is sent only when you press Send." => {
            "Prépare un rapport sur ce PC et vos applis Plume, ou une suggestion, pour le Discord de l'équipe Plume. Vous voyez tout d'abord ; rien n'est envoyé avant que vous appuyiez sur Envoyer."
        }
        "Prepare a report" => "Préparer un rapport",
        "Make a suggestion" => "Faire une suggestion",
        "Sent only when you press Send, to the Plume team's Discord. No name, no file: only your words and what is shown below." => {
            "Envoyé seulement quand vous appuyez sur Envoyer, au Discord de l'équipe Plume. Ni nom, ni fichier : seulement vos mots et ce qui est affiché ci-dessous."
        }
        "A problem" => "Un problème",
        "A suggestion" => "Une suggestion",
        "What happened? (optional)" => "Que s'est-il passé ? (facultatif)",
        "Your suggestion" => "Votre suggestion",
        "Sent with your words:" => "Envoyé avec vos mots :",
        "Send" => "Envoyer",
        "Sending…" => "Envoi…",
        "Sent" => "Envoyé",
        "Sent. Thank you! The Plume team will read it on Discord." => "Envoyé. Merci ! L'équipe Plume le lira sur Discord.",
        "Could not reach the Plume server. Check your internet connection, or copy the report and post it on Discord." => {
            "Impossible de joindre le serveur de Plume. Vérifiez votre connexion internet, ou copiez le rapport et publiez-le sur Discord."
        }
        "The Plume server did not answer in time. Try again later, or copy the report and post it on Discord." => {
            "Le serveur de Plume n'a pas répondu à temps. Réessayez plus tard, ou copiez le rapport et publiez-le sur Discord."
        }
        "Too many reports are being sent right now. Try again in a few minutes, or copy the report and post it on Discord." => {
            "Trop de rapports sont envoyés en ce moment. Réessayez dans quelques minutes, ou copiez le rapport et publiez-le sur Discord."
        }
        "Sending is switched off for now. Copy the report and post it on Discord instead." => {
            "L'envoi est coupé pour le moment. Copiez plutôt le rapport et publiez-le sur Discord."
        }
        "The Plume server refused the report. Copy it and post it on Discord instead." => {
            "Le serveur de Plume a refusé le rapport. Copiez-le plutôt et publiez-le sur Discord."
        }
        "Write a few words about your suggestion first." => "Écrivez d'abord quelques mots sur votre suggestion.",
        "Your text is too long: at most {n} characters." => "Votre texte est trop long : {n} caractères au plus.",
        "Wait {s} s before sending again." => "Attendez {s} s avant d'envoyer de nouveau.",
        "Copy" => "Copier",
        "Save as a file" => "Enregistrer dans un fichier",
        "Open Discord" => "Ouvrir Discord",
        "Copied to the clipboard." => "Copié dans le presse-papiers.",
        "Could not copy to the clipboard." => "Impossible de copier dans le presse-papiers.",
        "Saved in your Downloads folder: {file}" => "Enregistré dans votre dossier Téléchargements : {file}",
        "Could not save the report: {e}" => "Impossible d'enregistrer le rapport : {e}",
        // the apps still running the version before an update (stale.rs)
        "Still running the version before: {apps}." => "Encore sur la version d'avant : {apps}.",
        "Restart it" => "La relancer",
        "Restart them" => "Les relancer",
        "Restarting…" => "Relance…",
        "To finish the update, close {app} and open it again." => "Pour finir la mise à jour, fermez {app} et rouvrez-la.",
        "To finish the update, close these apps and open them again: {apps}." => "Pour finir la mise à jour, fermez ces applis et rouvrez-les : {apps}.",
        // the tools an app needs, fetched after its install (tools.rs)
        "Getting {tool}… {p} %" => "Téléchargement de {tool}… {p} %",
        "Getting {tool}…" => "Téléchargement de {tool}…",
        "You can already open {app}." => "Vous pouvez déjà ouvrir {app}.",
        "{app} needs {tools} (about {n} MB). You are on a metered connection: download now?" => {
            "{app} a besoin de {tools} (environ {n} Mo). Votre connexion est limitée : télécharger maintenant ?"
        }
        "Download" => "Télécharger",
        "{tools}: not downloaded yet." => "{tools} : téléchargement non terminé.",
        "{tools}: download failed ({why})." => "{tools} : échec du téléchargement ({why}).",
        "connection problem" => "problème de connexion",
        "the file was not the expected one" => "le fichier n'était pas celui attendu",
        "the disk is full or cannot be written" => "disque plein ou impossible d'y écrire",
        "something went wrong" => "une erreur s'est produite",
        "{app} will fetch what it needs when you use it." => "{app} téléchargera ce qu'il lui faut au besoin.",
        "{app} is ready: everything it needs is installed." => "{app} est prête : tout ce qu'il lui faut est installé.",
        // each app's own version (versions.rs, Repair)
        "{v} available" => "{v} disponible",
        "Update" => "Mettre à jour",
        "Updating…" => "Mise à jour…",
        "New versions: {apps}. Open apps take theirs when you restart them." => {
            "Nouvelles versions : {apps}. Les applis ouvertes prennent la leur à leur redémarrage."
        }
        "Your apps stay as they are: only Plume Suite itself is updated." => "Vos applis restent telles quelles : seule Plume Suite est mise à jour.",
        "Update available: see the Apps tab" => "Mise à jour disponible : voir l'onglet Applis",
        // the Apps page (list.rs): its groups, its search, what each app is
        "Every day" => "Au quotidien",
        "Files" => "Fichiers",
        "Sound and pictures" => "Son et images",
        "The PC" => "Le PC",
        "No longer updated" => "Mises à jour arrêtées",
        "These apps get no more updates. The ones you have keep working, with everything you saved in them." => {
            "Ces applis ne reçoivent plus de mises à jour. Celles que vous avez continuent de marcher, avec tout ce que vous y avez enregistré."
        }
        "Install all" => "Tout installer",
        "Waiting…" => "En attente…",
        "Find an app" => "Trouver une appli",
        "No app matches" => "Aucune appli trouvée",
        "Try another word: what the app does works too." => "Essayez un autre mot : ce que fait l'appli marche aussi.",
        "Web browser" => "Navigateur web",
        "File explorer" => "Explorateur de fichiers",
        "All your mail" => "Tous vos e-mails",
        "This PC from a phone" => "Ce PC depuis un téléphone",
        "Music and lyrics" => "Musique et paroles",
        "Send to your phone" => "Envoyer au téléphone",
        "Find and open anything" => "Tout trouver et ouvrir",
        "Encrypted vault" => "Coffre chiffré",
        "Photos and videos" => "Photos et vidéos",
        "What slows the PC" => "Ce qui ralentit le PC",
        "Free up space" => "Libérer de la place",
        "Automatic backups" => "Copies automatiques",
        "Clipboard history" => "Historique des copies",
        "Read, sign, merge" => "Lire, signer, fusionner",
        "Agenda and reminders" => "Agenda et rappels",
        "Change file formats" => "Changer de format",
        "Notes and sticky pads" => "Notes et pense-bêtes",
        "Video editing" => "Montage vidéo",
        "Photo editing, design" => "Retouche et création",
        "Screenshots and video" => "Captures et vidéos",
        "Clips of your games" => "Clips de vos jeux",
        "A faster Windows" => "Un Windows plus rapide",
        // the pages, the sidebar and the video's buttons (2.0.0)
        "On top of Windows' display scale." => "En plus de l'échelle d'affichage de Windows.",
        "Frosted glass over a soft coloured background. It asks a little more of the graphics card." => {
            "Du verre dépoli sur un fond doux et coloré. Il demande un peu plus à la carte graphique."
        }
        "Effects" => "Effets",
        "Open a window at sign-in" => "Ouvrent une fenêtre au démarrage",
        "A quiet day" => "Une journée calme",
        "Songs, events and backups show here as they come." => "Chansons, événements et sauvegardes s'affichent ici.",
        "Pause" => "Pause",
        "Sound" => "Son",
        "Large view" => "Vue agrandie",
        _ => en,
    }
}

/// `{name}` holes filled: `fill(tr("Open {app}"), &[("app", "Plume Music")])`.
pub fn fill(s: &str, vars: &[(&str, &str)]) -> String {
    crate::i18n::fill(s, vars)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn french_keeps_the_holes() {
        // every French text has the same {holes} as its English (the table is read from this file itself)
        let src = include_str!("i18n.rs");
        let hole = |s: &str| {
            let mut v: Vec<String> = s.match_indices('{').filter_map(|(i, _)| s[i..].find('}').map(|j| s[i..i + j + 1].to_string())).collect();
            v.sort();
            v
        };
        let mut n = 0;
        for line in src.lines() {
            let Some((en, fr)) = line.trim().split_once("\" => \"") else { continue };
            let (en, fr) = (en.trim_start_matches('"'), fr.trim_end_matches(',').trim_end_matches('"'));
            assert_eq!(hole(en), hole(fr), "{en}");
            n += 1;
        }
        assert!(n >= 7);
        let _ = tr("Today");
    }
}
