//! Les textes de Plume Suite, en anglais et en français. La langue est celle choisie dans Plume, sinon celle de Windows.

pub struct Strings {
    pub fr: bool,
    pub title: &'static str,
    pub welcome: &'static str,
    pub sub_none: &'static str,
    #[allow(dead_code)] // (no longer shown; still in the generated tables)
    pub desc: [&'static str; crate::apps::COUNT],
    #[allow(dead_code)]
    pub not_installed: &'static str,
    pub coming_soon: &'static str,
    pub fex_default: &'static str,
    pub install: &'static str,
    pub open: &'static str,
    pub remove: &'static str,
    pub cancel: &'static str,
    pub installing: &'static str,
    pub removing: &'static str,
    pub checking: &'static str,
    pub up_to_date: &'static str,
    pub dev_build: &'static str,
    pub offline: &'static str,
    pub available: &'static str,
    pub available_sub: &'static str,
    pub update_all: &'static str,
    pub downloading: &'static str,
    pub updating: &'static str,
    pub updated: &'static str,
    pub update_failed: &'static str,
    pub retry: &'static str,
    pub check_now: &'static str,
    pub missing_setup: &'static str,
    pub failed: &'static str,
    pub confirm_remove: &'static str,
    pub confirm_remove_needed: &'static str,
    pub installs_too: &'static str,
    pub website: &'static str,
    pub notes: &'static str,
    pub set_default: &'static str,
    #[allow(dead_code)]
    pub opening: &'static str,
    pub default_explain: &'static str,
    pub continue_: &'static str,
    pub default_opened: &'static str,
    pub broken: &'static str,
    /// Under Plume Viewer's card while it is in `apps::BROKEN`: what does not work yet.
    pub broken_viewer: &'static str,
    pub whats_new: &'static str,
    pub news_new: &'static str,
    pub news_new_sub: &'static str,
    pub news_have: &'static str,
    pub news_have_sub: &'static str,
    pub news_apps: &'static str,
    pub news_loading: &'static str,
    pub news_nothing: &'static str,
    pub news_back: &'static str,
    pub news_notes: &'static str,
    pub news_startup: &'static str,
    pub news_later: &'static str,
    pub news_skip: &'static str,
    pub news_update: &'static str,
    pub news_done: &'static str,
    pub news_close: &'static str,
    pub news_missed: &'static str,
    pub news_missed_sub: &'static str,
    pub news_missed_one: &'static str,
    pub news_missed_more: &'static str,
    pub news_missed_all: &'static str,
    /// The video of the what's new screen (its first slide): its title and sentence when the version gives none, its
    /// button, the download, and what the slide says when it cannot be shown.
    pub video_title: &'static str,
    pub video_text: &'static str,
    pub video_play: &'static str,
    pub video_downloading: &'static str,
    pub video_downloading_mb: &'static str,
    pub video_opening: &'static str,
    pub video_failed: &'static str,
    pub video_broken: &'static str,
    pub video_replay: &'static str,
    /// Dans la liste des langues : suivre celle de Windows.
    pub lang_auto: &'static str,
}

const EN: Strings = Strings {
    fr: false,
    title: "Plume Suite",
    welcome: "Your Plume apps",
    sub_none: "Pick the apps you want. Each one installs in a second, without administrator rights.",
    desc: [
        "The light browser: sleeping tabs, a built-in blocker, encrypted passwords.",
        "The file explorer that finds any file on your PC while you type.",
        "Gmail, Yahoo, iCloud and other mail, shown as safe text: no tracking pixels, no ads.",
        "Control this PC from your phone with a QR code.",
        "Your music and YouTube Music, playlists from Spotify and Apple Music, synced lyrics.",
        "Send files, photos and links between this PC and your phone with a QR code.",
        "Alt+Space, then type: apps, files, settings and quick sums, instantly.",
        "An encrypted vault for your passwords and 2FA codes, with auto-type.",
        "Your photos and videos: an instant viewer, a timeline and a player.",
        "See what slows your PC down, and stop it in one click.",
        "See what fills your drives and free space safely, step by step.",
        "Automatic backups of your folders to a drive or another PC.",
        "Clipboard history with Ctrl+Shift+V, pinned items and snippets.",
        "Read, annotate, sign, merge and split PDF files.",
        "Your agenda with reminders, recurring events and subscribed calendars.",
        "Drop a video, song or picture and get it in the format you need.",
        "Replaces Windows Notepad: tabs, find and replace, and sticky pads that stay on top.",
        "Edit your videos on a timeline: cuts, text, transitions and music, then export.",
        "Photo editing and graphic design in one app: layers, looks, text and templates.",
        "Measured performance tweaks for Windows, each one undoable in one click.",
        "Capture an area of the screen, draw on it at once, copy or save it. Records videos too.",
        "Keeps the last seconds of your game: one key saves a clip to trim and paste. Nothing is sent.",
    ],
    not_installed: "Not installed",
    coming_soon: "Coming soon",
    fex_default: "Folders and Win+E now open in Plume FEx. To undo it: Plume FEx, … menu.",
    install: "Install",
    open: "Open",
    remove: "Remove",
    cancel: "Cancel",
    installing: "Installing…",
    removing: "Removing…",
    checking: "Checking for updates…",
    up_to_date: "Plume Suite {v} · up to date",
    dev_build: "Plume Suite {v} · development build: updates are checked once installed",
    offline: "Plume Suite {v} · could not check for updates",
    available: "Plume Suite {v} is available",
    available_sub: "Every installed app is updated at once. Open apps take the new version when you restart them.",
    update_all: "Update everything",
    downloading: "Downloading {v}… {p} %",
    updating: "Installing the update…",
    updated: "Everything is up to date. Restart the apps that were open to use the new version.",
    update_failed: "The update did not work: {e}",
    retry: "Try again",
    check_now: "Check now",
    missing_setup: "The installer is missing from the Plume folder. Download Plume again from the website.",
    failed: "That did not work (error {e}).",
    confirm_remove: "Remove {app}?\n\nYour data stays on this PC: installing it again brings everything back.",
    confirm_remove_needed: "Remove {app}?\n\n{users} uses it and will ask to install it again. Your data stays on this PC.",
    installs_too: "Also installs {apps}, which it needs.",
    website: "Website",
    notes: "Release notes",
    set_default: "Set as default",
    opening: "Opening…",
    default_explain: "Make {app} your default app\n\nWindows asks you to confirm it. In the page that opens, click Set default at the top. On older versions of Windows, choose {app} for each file type instead.",
    continue_: "Continue",
    default_opened: "Windows Settings is open: click Set default to finish.",
    broken: "Broken",
    broken_viewer: "Connecting from some phones does not work yet.",
    whats_new: "What's new",
    news_new: "Plume Suite {v} is here",
    news_new_sub: "You have {v}. One update brings all your Plume apps up to date.",
    news_have: "You now have Plume Suite {v}",
    news_have_sub: "Here is what is new.",
    news_apps: "In this update",
    news_loading: "Loading what is new…",
    news_nothing: "The list of changes could not be loaded. You can read it in the full release notes.",
    news_back: "My apps",
    news_notes: "Full release notes",
    news_startup: "Show what's new when Windows starts",
    news_later: "Later",
    news_skip: "Skip this version",
    news_update: "Update now",
    news_done: "Updated",
    news_close: "Got it",
    news_missed: "What you missed",
    news_missed_sub: "Since version {v}, newest first",
    news_missed_one: "And one older update.",
    news_missed_more: "And {n} older updates.",
    news_missed_all: "All release notes",
    video_title: "What's new, in a video",
    video_text: "A short video of this update. It is downloaded only when you play it.",
    video_play: "Play the video",
    video_downloading: "Downloading the video… {p} %",
    video_downloading_mb: "Downloading the video… {n} MB",
    video_opening: "Opening the video…",
    video_failed: "The video could not be downloaded. Click to try again.",
    video_broken: "This video can't be played.",
    video_replay: "Watch again",
    lang_auto: "Windows' language",
};

const FR: Strings = Strings {
    fr: true,
    title: "Plume Suite",
    welcome: "Vos applis Plume",
    sub_none: "Choisissez les applis que vous voulez. Chacune s'installe en une seconde, sans droits administrateur.",
    desc: [
        "Le navigateur léger : onglets en veille, bloqueur intégré, mots de passe chiffrés.",
        "L'explorateur de fichiers qui trouve n'importe quel fichier de votre PC pendant que vous tapez.",
        "Gmail, Yahoo, iCloud et d'autres, affichés en texte sûr : pas de pixels espions, pas de pubs.",
        "Contrôlez ce PC depuis votre téléphone avec un QR code.",
        "Votre musique et YouTube Music, vos playlists Spotify et Apple Music, les paroles synchronisées.",
        "Envoyez fichiers, photos et liens entre ce PC et votre téléphone avec un QR code.",
        "Alt+Espace, puis tapez : applis, fichiers, paramètres et calculs, instantanément.",
        "Un coffre chiffré pour vos mots de passe et codes 2FA, avec saisie automatique.",
        "Vos photos et vidéos : une visionneuse instantanée, une frise et un lecteur.",
        "Voyez ce qui ralentit votre PC, et arrêtez-le en un clic.",
        "Voyez ce qui remplit vos disques et libérez de la place sans risque.",
        "Des sauvegardes automatiques de vos dossiers sur un disque ou un autre PC.",
        "L'historique du presse-papiers avec Ctrl+Maj+V, les éléments épinglés et les extraits.",
        "Lisez, annotez, signez, fusionnez et découpez vos PDF.",
        "Votre agenda avec rappels, événements récurrents et calendriers abonnés.",
        "Déposez une vidéo, un son ou une image et obtenez le format qu'il vous faut.",
        "Remplace le Bloc-notes de Windows : onglets, rechercher-remplacer et pense-bêtes toujours au premier plan.",
        "Montez vos vidéos sur une frise : coupes, textes, transitions et musique, puis exportez.",
        "Retouche photo et création graphique en une seule appli : calques, looks, textes et modèles.",
        "Des réglages de performance mesurés pour Windows, chacun annulable en un clic.",
        "Capturez une zone de l'écran, dessinez dessus aussitôt, copiez ou enregistrez. Fait aussi des vidéos.",
        "Garde les derniers instants de votre jeu : une touche en fait un clip à raccourcir et à coller. Rien n'est envoyé.",
    ],
    not_installed: "Pas installées",
    coming_soon: "Bientôt",
    fex_default: "Les dossiers et Win+E s'ouvrent maintenant dans Plume FEx. Pour l'annuler : Plume FEx, menu ….",
    install: "Installer",
    open: "Ouvrir",
    remove: "Retirer",
    cancel: "Annuler",
    installing: "Installation…",
    removing: "Retrait…",
    checking: "Recherche de mises à jour…",
    up_to_date: "Plume Suite {v} · à jour",
    dev_build: "Plume Suite {v} · version de développement : les mises à jour sont vérifiées une fois installée",
    offline: "Plume Suite {v} · impossible de vérifier les mises à jour",
    available: "Plume Suite {v} est disponible",
    available_sub: "Toutes les applis installées sont mises à jour d'un coup. Celles qui sont ouvertes prennent la nouvelle version à leur redémarrage.",
    update_all: "Tout mettre à jour",
    downloading: "Téléchargement de {v}… {p} %",
    updating: "Installation de la mise à jour…",
    updated: "Tout est à jour. Redémarrez les applis qui étaient ouvertes pour utiliser la nouvelle version.",
    update_failed: "La mise à jour n'a pas abouti : {e}",
    retry: "Réessayer",
    check_now: "Vérifier",
    missing_setup: "L'installeur manque dans le dossier de Plume. Téléchargez de nouveau Plume depuis le site.",
    failed: "Cela n'a pas marché (erreur {e}).",
    confirm_remove: "Retirer {app} ?\n\nVos données restent sur ce PC : le réinstaller retrouve tout.",
    confirm_remove_needed: "Retirer {app} ?\n\n{users} s'en sert et proposera de le réinstaller. Vos données restent sur ce PC.",
    installs_too: "Installe aussi {apps}, dont elle a besoin.",
    website: "Site web",
    notes: "Notes de version",
    set_default: "Définir par défaut",
    opening: "Ouverture…",
    default_explain: "Faire de {app} votre appli par défaut\n\nWindows vous demande de le confirmer. Dans la page qui s'ouvre, cliquez sur Définir par défaut, en haut. Sur les versions plus anciennes de Windows, choisissez {app} pour chaque type de fichier.",
    continue_: "Continuer",
    default_opened: "Les Paramètres de Windows sont ouverts : cliquez sur Définir par défaut pour terminer.",
    broken: "En panne",
    broken_viewer: "La connexion depuis certains téléphones ne marche pas encore.",
    whats_new: "Nouveautés",
    news_new: "Plume Suite {v} est là",
    news_new_sub: "Vous avez la {v}. Une seule mise à jour met à jour toutes vos applis Plume.",
    news_have: "Vous avez maintenant Plume Suite {v}",
    news_have_sub: "Voici ce qui est nouveau.",
    news_apps: "Dans cette mise à jour",
    news_loading: "Chargement des nouveautés…",
    news_nothing: "La liste des changements n'a pas pu être chargée. Vous pouvez la lire dans les notes complètes.",
    news_back: "Mes applis",
    news_notes: "Notes de version complètes",
    news_startup: "Montrer les nouveautés au démarrage de Windows",
    news_later: "Plus tard",
    news_skip: "Ignorer cette version",
    news_update: "Mettre à jour",
    news_done: "Mise à jour faite",
    news_close: "C'est vu",
    news_missed: "Ce que vous avez manqué",
    news_missed_sub: "Depuis la version {v}, la plus récente d'abord",
    news_missed_one: "Et une mise à jour plus ancienne.",
    news_missed_more: "Et {n} mises à jour plus anciennes.",
    news_missed_all: "Toutes les notes de version",
    video_title: "Les nouveautés en vidéo",
    video_text: "Une courte vidéo de cette mise à jour. Elle n'est téléchargée que si vous la lancez.",
    video_play: "Lire la vidéo",
    video_downloading: "Téléchargement de la vidéo… {p} %",
    video_downloading_mb: "Téléchargement de la vidéo… {n} Mo",
    video_opening: "Ouverture de la vidéo…",
    video_failed: "La vidéo n'a pas pu être téléchargée. Cliquez pour réessayer.",
    video_broken: "Cette vidéo ne peut pas être lue.",
    video_replay: "Revoir",
    lang_auto: "Langue de Windows",
};

/// Langue choisie dans Plume (le navigateur, ou Plume Suite), sinon celle de Windows.
pub fn french() -> bool {
    // (the same choice as the rest of Plume: Plume Suite's setting decides, "Windows' language" included; Plume
    // Web's only when Plume Suite has none)
    plume_ui::lang::Lang::system() == plume_ui::lang::Lang::Fr
}

pub fn strings(fr: bool) -> &'static Strings {
    // (another language than English and French: plume-ui `lang`, the generated `i18n_more`)
    if let Some(s) = crate::i18n_more::strings() {
        return s;
    }
    if fr { &FR } else { &EN }
}

/// Remplace {v}, {p}, {e}, {n} et {app}.
pub fn fill(s: &str, pairs: &[(&str, &str)]) -> String {
    let mut out = s.to_string();
    for (k, v) in pairs {
        out = out.replace(&format!("{{{k}}}"), v);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::{ALL, App};

    /// La raison montrée sous une appli en panne vient de la table de la langue, comme tout autre texte : une table
    /// traduite (ici le français, avec `fr: false` comme les tables générées de l'espagnol, l'allemand…) la donne.
    #[test]
    fn broken_reason_follows_the_language() {
        let other = Strings { fr: false, ..FR };
        for app in ALL {
            if let Some(en) = app.broken_why(&EN) {
                let shown = app.broken_why(&other).unwrap();
                assert!(!en.is_empty() && !shown.is_empty(), "{}", app.key());
                assert_ne!(shown, en, "{}: the reason stays in English in another language", app.key());
                assert_eq!(Some(shown), app.broken_why(&FR), "{}", app.key());
            }
        }
        assert!(App::Viewer.broken_why(&EN).is_some());
    }
}
