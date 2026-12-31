//! English and French here, the other languages of Plume in `i18n_more`. The interface is written in English; `tr` gives the French when Plume Backup speaks French
//! (its setting, otherwise the suite's, otherwise Windows').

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
    while let Some(a) = rest.find("{}") {
        out.push_str(&rest[..a]);
        out.push_str(args.get(i).copied().unwrap_or(""));
        i += 1;
        rest = &rest[a + 2..];
    }
    out.push_str(rest);
    out
}

/// 1204 → "1,204" (English), "1 204" (French), "1.204" (German).
pub fn count(n: u64) -> String {
    plume_ui::lang::count(plume_ui::dates::lang(french()), n)
}

/// "1 file", "12 files".
pub fn files(n: u64) -> String {
    if n == 1 { tr("1 file").into() } else { fill(tr("{} files"), &[&count(n)]) }
}

/// 1_500_000 → "1.4 MB" (English), "1,4 Mo" (French), "1,4 MB" (German).
pub fn size(b: u64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut v = b as f64;
    let mut u = 0;
    while v >= 1024.0 && u < units.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    let s = if u == 0 || v >= 100.0 { format!("{v:.0}") } else { format!("{v:.1}") };
    plume_ui::lang::size(plume_ui::dates::lang(french()), &format!("{s} {}", units[u]))
}

/// A moment, near `now`: "Today 14:30", "Yesterday 09:05", "Nov 3, 14:30", "Nov 3, 2025".
pub fn when(t: u64, now: u64) -> String {
    if t == 0 {
        return String::new();
    }
    let lang = plume_ui::dates::lang(french());
    let l = crate::sys::local(t);
    let hm = format!("{:02}:{:02}", l.hour, l.minute);
    let today = crate::sys::day_start(now);
    if t >= today && t < crate::sys::clock_at(now, 1, 0) {
        return format!("{} {hm}", plume_ui::dates::today(lang));
    }
    if t < today && t >= crate::sys::clock_at(now, -1, 0) {
        return format!("{} {hm}", plume_ui::dates::yesterday(lang));
    }
    use plume_ui::{dates, lang::Lang};
    let (d, m) = (l.day as u32, l.month as u32);
    let this_year = crate::sys::local(now).year == l.year;
    match lang {
        // (as it was written before the other languages)
        Lang::En => format!("{}, {}", dates::day_month_short(lang, d, m), if this_year { hm } else { l.year.to_string() }),
        _ if this_year => format!("{} {hm}", dates::day_month_short(lang, d, m)),
        _ => dates::date_short(lang, d, m, l.year as i64),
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
        "Stopped. The next backup carries on from there." => "Arrêtée. La prochaine sauvegarde reprendra là où elle s'est arrêtée.",
        "Add at least one folder to back up." => "Ajoutez au moins un dossier à sauvegarder.",
        "Choose where to save the backup." => "Choisissez où enregistrer la sauvegarde.",
        "The destination is not available: plug in the drive or check the network share." => {
            "La destination n'est pas disponible : branchez le disque ou vérifiez le partage réseau."
        }
        "A folder to back up is missing: {}. Nothing was changed." => "Un dossier à sauvegarder est introuvable : {}. Rien n'a été modifié.",
        "The backup can't be inside a folder it backs up." => "La sauvegarde ne peut pas se trouver dans un dossier qu'elle sauvegarde.",
        "The destination is full." => "La destination est pleine.",
        "Error: {}" => "Erreur : {}",
        "{}: {}" => "{} : {}",
        "Plume Backup: backing up {}… {} %" => "Plume Backup : sauvegarde de {}… {} %",
        "Plume Backup: last backup {}" => "Plume Backup : dernière sauvegarde {}",
        "Backup done" => "Sauvegarde terminée",
        "{}: {} copied, {} in all." => "{} : {} copiés, {} en tout.",
        "1 file" => "1 fichier",
        "Restored: {}" => "Restauré : {}",
        "The different file that was there is kept, with “before restore” in its name." => {
            "Le fichier différent qui s'y trouvait est gardé, avec « before restore » dans son nom."
        }
        "Backup done, with problems" => "Sauvegarde terminée, avec des problèmes",
        "{}: {} files could not be backed up." => "{} : {} fichiers n'ont pas pu être sauvegardés.",
        "Backup failed" => "La sauvegarde a échoué",
        "Backup {}" => "Sauvegarde {}",
        "Backup" => "Sauvegarde",
        "Plan “{}” saved" => "Plan « {} » enregistré",
        "Plan “{}” deleted. Its backups are still on the destination." => "Plan « {} » supprimé. Ses sauvegardes restent sur la destination.",
        "Choose a file or a folder first." => "Choisissez d'abord un fichier ou un dossier.",
        "Already there and identical: nothing to restore." => "Déjà en place et identique : rien à restaurer.",
        "Restored {} to {}" => "{} restaurés dans {}",
        "{} different files that were there are kept, with “before restore” in their name." => {
            "{} fichiers différents qui s'y trouvaient sont gardés, avec « before restore » dans leur nom."
        }
        "{} could not be restored." => "{} n'ont pas pu être restaurés.",
        "Folder to back up" => "Dossier à sauvegarder",
        "Where to save the backup" => "Où enregistrer la sauvegarde",
        "Restore to this folder" => "Restaurer dans ce dossier",
        "Only when you ask" => "Seulement quand vous le demandez",
        "Every hour" => "Toutes les heures",
        "Every day from {}" => "Chaque jour à partir de {}",
        "When the drive is plugged in" => "Quand le disque est branché",
        "Mirror" => "Miroir",
        "Versions: all kept" => "Versions : toutes gardées",
        "Versions: {} kept" => "Versions : {} gardées",
        ", {} days at most" => ", {} jours au plus",
        "{} days" => "{} jours",
        "Backups" => "Sauvegardes",
        "Restore" => "Restaurer",
        "Settings" => "Réglages",
        "Backing up {}" => "Sauvegarde de {}",
        "Your folders, copied automatically to a drive, another folder or a PC on your network." => {
            "Vos dossiers, copiés automatiquement sur un disque, dans un autre dossier ou sur un PC de votre réseau."
        }
        "New plan" => "Nouveau plan",
        "No backup plan yet" => "Aucun plan de sauvegarde",
        "Create a plan" => "Créer un plan",
        "Stop" => "Arrêter",
        "Back up now" => "Sauvegarder",
        "Looking at the files…" => "Examen des fichiers…",
        "Tidying up old versions…" => "Rangement des anciennes versions…",
        "Waiting for its turn" => "En attente de son tour",
        "Never backed up" => "Jamais sauvegardé",
        "Edit the plan" => "Modifier le plan",
        "Name" => "Nom",
        "Name of the plan" => "Nom du plan",
        "Folders to back up" => "Dossiers à sauvegarder",
        "No folder yet." => "Aucun dossier pour l'instant.",
        "Add a folder…" => "Ajouter un dossier…",
        "Save to" => "Enregistrer sur",
        "A USB drive, another disk or folder, or a network share such as \\\\PC\\Backups. A USB drive is found again even if Windows gives it another letter." => {
            "Une clé ou un disque USB, un autre disque ou dossier, ou un partage réseau comme \\\\PC\\Sauvegardes. Un disque USB est retrouvé même si Windows lui donne une autre lettre."
        }
        "Removable drive" => "Disque amovible",
        "Network share" => "Partage réseau",
        "Disk of this PC" => "Disque de ce PC",
        "Choose…" => "Choisir…",
        "When" => "Quand",
        "Every day" => "Chaque jour",
        "Only when I ask" => "Quand je le demande",
        "From" => "À partir de",
        "How" => "Comment",
        "Each backup is a complete dated copy you can go back to. Files that did not change are shared between copies, so they take no extra space." => {
            "Chaque sauvegarde est une copie complète et datée où revenir. Les fichiers qui n'ont pas changé sont partagés entre les copies : ils ne prennent pas plus de place."
        }
        "One copy, kept identical to your folders. Files you delete are moved to a dated “deleted” folder at the destination, never simply erased." => {
            "Une seule copie, gardée identique à vos dossiers. Les fichiers que vous supprimez vont dans un dossier daté « deleted » sur la destination, jamais simplement effacés."
        }
        "Versions" => "Versions",
        "All" => "Toutes",
        "Versions kept" => "Versions gardées",
        "Oldest version kept" => "Version la plus ancienne gardée",
        "Removed files kept" => "Fichiers retirés gardés",
        "Leave out" => "Laisser de côté",
        "Patterns, for example *.iso, node_modules, Videos/Raw" => "Motifs, par exemple *.iso, node_modules, Vidéos/Brut",
        "Skip temporary files" => "Ignorer les fichiers temporaires",
        "*.tmp, ~$ files of Office, Thumbs.db, unfinished downloads…" => "*.tmp, fichiers ~$ d'Office, Thumbs.db, téléchargements inachevés…",
        "Check each copy" => "Vérifier chaque copie",
        "Reads every copied file back and compares it with the original. Slower." => "Relit chaque fichier copié et le compare à l'original. Plus lent.",
        "Paused" => "En pause",
        "While paused, the schedule does not start this backup." => "En pause, la planification ne lance pas cette sauvegarde.",
        "Save" => "Enregistrer",
        "Cancel" => "Annuler",
        "Delete the plan" => "Supprimer le plan",
        "Pick a backup by its date, then a file or a folder to put back." => "Choisissez une sauvegarde par sa date, puis un fichier ou un dossier à remettre.",
        "Create a plan first: its backups will show here." => "Créez d'abord un plan : ses sauvegardes apparaîtront ici.",
        "Looking for the backups…" => "Recherche des sauvegardes…",
        "No backup yet." => "Aucune sauvegarde pour l'instant.",
        "Mirror (interrupted: partly updated)" => "Miroir (interrompu : en partie à jour)",
        "{} files" => "{} fichiers",
        "Size" => "Taille",
        "Modified" => "Modifié",
        "This folder is empty." => "Ce dossier est vide.",
        "Restore to its place" => "Restaurer à sa place",
        "Restore to…" => "Restaurer vers…",
        "Its place: {}" => "Sa place : {}",
        "Not one of this plan's folders: only “Restore to…” can put it back." => "Pas un dossier de ce plan : seul « Restaurer vers… » peut le remettre.",
        "This is not one of the plan's folders on this PC. Use “Restore to…” to choose where it goes." => {
            "Ce n'est pas un des dossiers du plan sur ce PC. Utilisez « Restaurer vers… » pour choisir où il va."
        }
        "The backup folder holds a link that Plume Backup did not make: {}. Nothing was changed. Remove the link, then try again." => {
            "Le dossier de sauvegarde contient un lien que Plume Backup n'a pas créé : {}. Rien n'a été modifié. Supprimez ce lien, puis réessayez."
        }
        "Restoring…" => "Restauration…",
        "Choose a file or a folder." => "Choisissez un fichier ou un dossier.",
        "In the background" => "En arrière-plan",
        "Start with Windows" => "Démarrer avec Windows",
        "In the background, so scheduled backups run without opening the window." => {
            "En arrière-plan, pour que les sauvegardes planifiées tournent sans ouvrir la fenêtre."
        }
        "Keep running near the clock" => "Rester actif près de l'horloge",
        "When the window is closed, backups keep their schedule." => "Quand la fenêtre est fermée, les sauvegardes gardent leur planification.",
        "Notifications" => "Notifications",
        "When a backup is done" => "Quand une sauvegarde est terminée",
        "When a backup fails or skips files" => "Quand une sauvegarde échoue ou ignore des fichiers",
        "Appearance" => "Apparence",
        "Language" => "Langue",
        "System" => "Système",
        "Theme" => "Thème",
        "Dark" => "Sombre",
        "Light" => "Clair",
        "About" => "À propos",
        "Your backups go only where you choose: a drive, a folder, or a share on your network. Plume Backup never sends anything online, and it never changes or deletes anything in the folders it backs up." => {
            "Vos sauvegardes vont seulement où vous le choisissez : un disque, un dossier ou un partage de votre réseau. Plume Backup n'envoie jamais rien en ligne, et ne modifie ni ne supprime jamais rien dans les dossiers qu'il sauvegarde."
        }
        "The plan goes away. Its backups stay on the destination, where you can still open them." => {
            "Le plan disparaît. Ses sauvegardes restent sur la destination, où vous pouvez toujours les ouvrir."
        }
        "Delete the plan “{}”?" => "Supprimer le plan « {} » ?",
        "Delete" => "Supprimer",
        "No limit" => "Sans limite",
        "Forever" => "Toujours",
        "Open Plume Backup" => "Ouvrir Plume Backup",
        "Back up all now" => "Tout sauvegarder maintenant",
        "Quit" => "Quitter",
        "The plan needs a name." => "Le plan doit avoir un nom.",
        "The folders must be full paths." => "Les dossiers doivent être des chemins complets.",
        "No plan named “{}”" => "Aucun plan nommé « {} »",
        "This plan is paused in Plume Backup." => "Ce plan est en pause dans Plume Backup.",
        "Files: {}, copied: {}, unchanged: {}, errors: {}" => "Fichiers : {}, copiés : {}, inchangés : {}, erreurs : {}",
        "Plan saved." => "Plan enregistré.",
        "Plan already up to date." => "Plan déjà à jour.",
        "Plume Backup is running but did not answer." => "Plume Backup tourne mais n'a pas répondu.",
        "Plume Backup closed before answering." => "Plume Backup s'est fermé avant de répondre.",
        "Plume Backup did not finish in time." => "Plume Backup n'a pas fini à temps.",
        // 2.0: the plans at a glance, what a backup changed, the search
        "Something needs your attention." => "Quelque chose demande votre attention.",
        "A backup is in progress." => "Une sauvegarde est en cours.",
        "Nothing has been backed up yet." => "Rien n'a encore été sauvegardé.",
        "Your folders are backed up." => "Vos dossiers sont sauvegardés.",
        "See them" => "Les voir",
        "Try again" => "Réessayer",
        "Backing up" => "En cours",
        "Up to date" => "À jour",
        "Files left out" => "Fichiers laissés",
        "Stopped" => "Arrêtée",
        "Destination missing" => "Destination absente",
        "{} days old" => "{} jours",
        "One file could not be backed up. Close the program that uses it, then back up again." => {
            "Un fichier n'a pas pu être sauvegardé. Fermez le programme qui l'utilise, puis relancez."
        }
        "{} files could not be backed up. Close the programs that use them, then back up again." => {
            "{} fichiers n'ont pas pu être sauvegardés. Fermez les programmes qui les utilisent, puis relancez."
        }
        "Free some space there, or keep fewer versions." => "Libérez de la place, ou gardez moins de versions.",
        "Put it back, or take it out of the plan." => "Remettez-le en place, ou retirez-le du plan.",
        "The schedule found no moment to run. Back up now, or choose another moment for this plan." => {
            "La planification n'a pas trouvé de moment. Sauvegardez maintenant, ou choisissez un autre moment pour ce plan."
        }
        "Last backup" => "Dernière sauvegarde",
        "Next backup" => "Prochaine sauvegarde",
        "Free space" => "Espace libre",
        "of {}" => "sur {}",
        "Nothing had changed" => "Rien n'avait changé",
        "{} copied" => "{} copiés",
        "{} changed" => "{} modifiés",
        "{} removed" => "{} retirés",
        "{} versions" => "{} versions",
        "When you ask" => "À la demande",
        "With the drive" => "Avec le disque",
        "With the destination" => "Avec la destination",
        "In a moment" => "Dans un instant",
        "Tomorrow {}" => "Demain {}",
        "Less than a minute left" => "Moins d'une minute",
        "About {} min left" => "Environ {} min restantes",
        "About {} h left" => "Environ {} h restantes",
        "{} of {} files" => "{} fichiers sur {}",
        "{} of {}" => "{} sur {}",
        "{}: less" => "{} : moins",
        "{}: more" => "{} : plus",
        "Leave out {}" => "Retirer {}",
        "They were open in another program, or could not be read. Their previous copy, if there was one, is kept." => {
            "Ils étaient ouverts dans un autre programme, ou illisibles. Leur copie précédente, s'il y en avait une, est gardée."
        }
        "Files left out of the last backup" => "Fichiers absents de la dernière sauvegarde",
        "Find a file in every backup" => "Chercher dans les sauvegardes",
        "Removed files" => "Fichiers retirés",
        "Only what changed" => "Ce qui a changé",
        "Recent backups" => "Sauvegardes récentes",
        "Nothing found" => "Rien trouvé",
        "No file kept in these backups has this name." => "Aucun fichier gardé dans ces sauvegardes ne porte ce nom.",
        "This backup holds the same files as the one before." => "Cette sauvegarde contient les mêmes fichiers que la précédente.",
        "New" => "Nouveau",
        "Changed" => "Modifié",
        "Removed" => "Retiré",
        "Parent folder" => "Dossier parent",
        "Version: {}" => "Version : {}",
        "Stopped. Already restored: {}" => "Arrêté. Déjà restaurés : {}",
        "Remove the oldest versions" => "Retirer les plus anciennes versions",
        "Remove the oldest versions?" => "Retirer les plus anciennes versions ?",
        "Remove" => "Retirer",
        "They go one at a time, until the backup fits. The last {} always stay. The plan does the same the next time its destination is full." => {
            "Elles partent une par une, jusqu'à ce que la sauvegarde tienne. Les {} dernières restent toujours. Le plan fera de même la prochaine fois que sa destination sera pleine."
        }
        "Make room when the destination is full" => "Faire de la place quand la destination est pleine",
        "The oldest versions go, one at a time, never the last {}." => "Les plus anciennes versions partent, une par une, jamais les {} dernières.",
        "The destination was full. Oldest versions removed: {}." => "La destination était pleine. Plus anciennes versions retirées : {}.",
        "No plan backs up this folder." => "Aucun plan ne sauvegarde ce dossier.",
        // 2.0.1
        "Too big for this drive." => "Trop gros pour ce disque.",
        // 2.1, encrypted plans
        "This file of the backup is damaged: it cannot be read." => "Ce fichier de la sauvegarde est abîmé : il ne peut pas être lu.",
        "The files of this folder are encrypted by Plume Backup. To open them: Plume Backup, Restore, “Open other backups…”, then this drive and the password." => {
            "Les fichiers de ce dossier sont chiffrés par Plume Backup. Pour les ouvrir : Plume Backup, Restaurer, « Ouvrir d'autres sauvegardes… », puis ce disque et le mot de passe."
        }
        "This Windows account cannot read the key of this encrypted backup. Open Restore and type the password." => {
            "Ce compte Windows ne peut pas lire la clé de cette sauvegarde chiffrée. Ouvrez Restaurer et tapez le mot de passe."
        }
        "The password needs at least {} characters." => "Le mot de passe doit avoir au moins {} caractères.",
        "The two passwords are not the same." => "Les deux mots de passe ne sont pas les mêmes.",
        "This does not open these backups. Check the password, or type the recovery text." => {
            "Cela n'ouvre pas ces sauvegardes. Vérifiez le mot de passe, ou tapez le texte de secours."
        }
        "Save the recovery text" => "Enregistrer le texte de secours",
        "Text" => "Texte",
        "Recovery text of “{}”" => "Texte de secours de « {} »",
        "To use it: Plume Backup, Restore, “Open other backups…”, then the drive. Type this text in the place of the password." => {
            "Pour s'en servir : Plume Backup, Restaurer, « Ouvrir d'autres sauvegardes… », puis le disque. Tapez ce texte à la place du mot de passe."
        }
        "Saved: {}" => "Enregistré : {}",
        "Encryption" => "Chiffrement",
        "Recovery text…" => "Texte de secours…",
        "Another PC asks for the password to restore. The password cannot be changed." => {
            "Un autre PC demande le mot de passe pour restaurer. Le mot de passe ne peut pas être changé."
        }
        "This backup is encrypted" => "Cette sauvegarde est chiffrée",
        "Encryption is chosen when a plan is made. To encrypt these folders, make a new plan." => {
            "Le chiffrement se choisit à la création d'un plan. Pour chiffrer ces dossiers, créez un nouveau plan."
        }
        "On this PC, your Windows account restores the files without asking. If the password is forgotten and the recovery text is lost, nobody can open these backups any more. The password cannot be changed later." => {
            "Sur ce PC, votre compte Windows restaure les fichiers sans rien demander. Si le mot de passe est oublié et le texte de secours perdu, plus personne ne peut ouvrir ces sauvegardes. Le mot de passe ne peut pas être changé ensuite."
        }
        "Only the password or the recovery text opens the files. Their names, sizes and dates stay visible." => {
            "Seul le mot de passe ou le texte de secours ouvre les fichiers. Leurs noms, tailles et dates restent visibles."
        }
        "Encrypt this backup" => "Chiffrer cette sauvegarde",
        "Password" => "Mot de passe",
        "The same password again" => "Le même mot de passe encore une fois",
        "These backups are encrypted." => "Ces sauvegardes sont chiffrées.",
        "Type their password, or the recovery text, to restore the files." => "Tapez leur mot de passe, ou le texte de secours, pour restaurer les fichiers.",
        "Open" => "Ouvrir",
        "Password or recovery text" => "Mot de passe ou texte de secours",
        "It opens the backup if the password is forgotten. Print it, or save it away from the backup drive: whoever has it can read the files. It can be shown again in the plan, on this PC." => {
            "Il ouvre la sauvegarde si le mot de passe est oublié. Imprimez-le, ou enregistrez-le ailleurs que sur le disque de sauvegarde : qui l'a peut lire les fichiers. Il peut être montré à nouveau dans le plan, sur ce PC."
        }
        "Save as a file…" => "Enregistrer dans un fichier…",
        "Type the password" => "Taper le mot de passe",
        // 2.1
        "Another file has the same name, except for its capitals." => "Un autre fichier a le même nom, aux majuscules près.",
        "The copy does not match the original." => "La copie ne correspond pas à l'original.",
        "A folder has this name." => "Un dossier porte ce nom.",
        "The file that is there could not be kept." => "Le fichier déjà en place n'a pas pu être gardé.",
        "No backup for {} days" => "Aucune sauvegarde depuis {} jours",
        "Not backed up yet" => "Pas encore sauvegardé",
        "The folders or the destination changed after the last backup, which does not cover them." => {
            "Les dossiers ou la destination ont changé après la dernière sauvegarde, qui ne les couvre pas."
        }
        "One file is only in the cloud (OneDrive or another): this backup does not hold it as it is now." => {
            "Un fichier est seulement dans le cloud (OneDrive ou autre) : cette sauvegarde ne l'a pas dans son état actuel."
        }
        "{} files are only in the cloud (OneDrive or another): this backup does not hold them as they are now." => {
            "{} fichiers sont seulement dans le cloud (OneDrive ou autre) : cette sauvegarde ne les a pas dans leur état actuel."
        }
        "Download and back up" => "Télécharger et sauvegarder",
        "Leave them out" => "Les laisser de côté",
        "Back up files that are only in the cloud" => "Sauvegarder les fichiers qui sont seulement dans le cloud",
        "OneDrive and others can keep a file online only. Backing it up downloads it to this PC." => {
            "OneDrive et d'autres peuvent garder un fichier seulement en ligne. Le sauvegarder le télécharge sur ce PC."
        }
        "Files that could not be restored" => "Fichiers qui n'ont pas pu être restaurés",
        "They could not be read from the backup, or written where they go. The backup still holds what it held." => {
            "Ils n'ont pas pu être lus dans la sauvegarde, ou écrits à leur place. La sauvegarde contient toujours ce qu'elle contenait."
        }
        "Open other backups…" => "Ouvrir d'autres sauvegardes…",
        "Folder or drive that holds the backups" => "Dossier ou disque qui contient les sauvegardes",
        "There are no backups made by Plume Backup there." => "Il n'y a pas de sauvegarde faite par Plume Backup à cet endroit.",
        "These backups belong to no plan of this PC: “Restore to…” puts the selection back where you choose." => {
            "Ces sauvegardes ne viennent d'aucun plan de ce PC : « Restaurer vers… » remet la sélection où vous voulez."
        }
        "The backups do not hold it yet." => "Les sauvegardes ne le contiennent pas encore.",
        _ => en,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holes_counts_and_sizes() {
        set("en");
        assert_eq!(fill("{} of {}", &["3", "10"]), "3 of 10");
        assert_eq!(fill("no holes", &["x"]), "no holes");
        assert_eq!(count(1_234_567), "1,234,567");
        assert_eq!(count(999), "999");
        assert_eq!(size(512), "512 B");
        assert_eq!(size(1536), "1.5 KB");
        assert_eq!(size(300 << 20), "300 MB");
        let now = crate::engine::now();
        assert!(when(now, now).starts_with("Today "));
        assert!(when(crate::sys::clock_at(now, -1, 12), now).starts_with("Yesterday "));
        assert_eq!(when(0, now), "");
    }
}
