//! English and French. The interface is written in English; `tr` gives the French when Plume speaks French
//! (Plume Task's choice, otherwise the Suite's, otherwise Windows').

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
    plume_ui::lang::decimal_comma(plume_ui::dates::lang(french()))
}

/// What groups the thousands: "1,234,567", "1 234 567", "1.234.567".
pub fn thousands() -> char {
    plume_ui::lang::thousands(plume_ui::dates::lang(french()))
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
        "Apps" => "Applications",
        "Performance" => "Performances",
        "Startup apps" => "Démarrage",
        "Settings" => "Réglages",
        "Background processes" => "Processus en arrière-plan",
        "Name" => "Nom",
        "Processor" => "Processeur",
        "Memory" => "Mémoire",
        "Disk" => "Disque",
        "Graphics" => "Graphique",
        "Network" => "Réseau",
        "Battery impact" => "Impact batterie",
        "Very low" => "Très faible",
        "Low" => "Faible",
        "Moderate" => "Modéré",
        "High" => "Élevé",
        "Very high" => "Très élevé",
        "Search a program, a process or a PID" => "Chercher un programme, un processus, un PID",
        "End task" => "Fin de tâche",
        "Details" => "Détails",
        "Show" => "Voir",
        "Open file location" => "Ouvrir l'emplacement",
        "Show its processes" => "Voir ses processus",
        "Collapse" => "Replier",
        "{} programs, {} processes" => "{} programmes, {} processus",
        "Reading the programs…" => "Lecture des programmes…",
        "No program matches this search." => "Aucun programme ne correspond à cette recherche.",
        "The list is paused." => "La liste est en pause.",
        "No program matches this search" => "Aucun programme ne correspond",
        "Nothing here is called \u{201c}{}\u{201d}." => "Rien ici ne s'appelle \u{ab}\u{a0}{}\u{a0}\u{bb}.",
        "Clear the search" => "Effacer la recherche",
        "The list is paused" => "La liste est en pause",
        "Refreshing is paused in the settings." => "L'actualisation est en pause dans les réglages.",
        "Resume" => "Reprendre",
        "It takes a second." => "Cela prend une seconde.",
        "Nothing starts with Windows" => "Rien ne démarre avec Windows",
        "Programs set to open at sign-in will show here." => "Les programmes qui s'ouvrent à la connexion apparaîtront ici.",
        "{} programs, {} on" => "{} programmes, {} activés",
        "Appearance" => "Apparence",
        "Numbers" => "Chiffres",
        "About" => "À propos",
        "Slower uses even less of the processor." => "Plus lent sollicite encore moins le processeur.",
        // the summary
        "Your PC is running smoothly" => "Votre PC tourne sans souci",
        "Nothing is slowing it down right now." => "Rien ne le ralentit en ce moment.",
        "Nothing is slowing it down. The busiest program is {} ({} of the processor)." => {
            "Rien ne le ralentit. Le programme le plus actif est {} ({} du processeur)."
        }
        "Memory is almost full" => "La mémoire est presque pleine",
        "Memory is filling up" => "La mémoire se remplit",
        "{} uses {}. Closing programs you don't need frees memory." => "{} utilise {}. Fermer les programmes inutiles libère de la mémoire.",
        "The processor is working hard" => "Le processeur est très sollicité",
        "The processor is busy" => "Le processeur est occupé",
        "{} uses {} of it. End it if you don't need it now." => "{} en utilise {}. Arrêtez-le si vous n'en avez pas besoin maintenant.",
        "The disk is very busy" => "Le disque est très sollicité",
        "The disk is busy" => "Le disque est occupé",
        "{} reads and writes the most ({})." => "{} lit et écrit le plus ({}).",
        "The graphics card is working hard" => "La carte graphique est très sollicitée",
        "The graphics card is busy" => "La carte graphique est occupée",
        "{} uses {} of it." => "{} en utilise {}.",
        "{} uses {} of the processor." => "{} utilise {} du processeur.",
        // end task
        "End {}?" => "Arrêter {} ?",
        "Plume Task can't end {}" => "Plume Task ne peut pas arrêter {}",
        "It will close. Anything not saved in it will be lost." => "Il va se fermer. Ce qui n'y est pas enregistré sera perdu.",
        "Its {} processes will close. Anything not saved in it will be lost." => "Ses {} processus vont se fermer. Ce qui n'y est pas enregistré sera perdu.",
        "{} of its {} processes will close; the others can't be ended. {}" => {
            "{} de ses {} processus vont se fermer ; les autres ne peuvent pas être arrêtés. {}"
        }
        "It runs as administrator. To end it, open Plume Task as administrator." => {
            "Il tourne en administrateur. Pour l'arrêter, ouvrez Plume Task en administrateur."
        }
        "It is part of Windows, which protects it." => "Il fait partie de Windows, qui le protège.",
        "It is a Windows service. Services are stopped from Windows' Services app." => {
            "C'est un service de Windows. Les services s'arrêtent depuis l'application Services de Windows."
        }
        "Close its window instead." => "Fermez plutôt sa fenêtre.",
        "It has already closed." => "Il s'est déjà fermé.",
        // a program that is stuck
        "Not responding" => "Ne répond pas",
        "{} is not responding" => "{} ne répond pas",
        "It may be busy: give it a moment. If it doesn't come back, end it; what isn't saved in it is lost." => {
            "Il est peut-être occupé : laissez-lui un moment. S'il ne revient pas, arrêtez-le ; ce qui n'y est pas enregistré est perdu."
        }
        // Windows Explorer
        "Restart" => "Redémarrer",
        "Restart Windows Explorer?" => "Redémarrer l'Explorateur Windows ?",
        "The taskbar, the desktop and the open folder windows close, then come back after a few seconds. Your other programs stay open; a copy of files in progress stops." => {
            "La barre des tâches, le bureau et les fenêtres de dossiers se ferment, puis reviennent après quelques secondes. Vos autres programmes restent ouverts ; une copie de fichiers en cours s'arrête."
        }
        "Windows Explorer has restarted." => "L'Explorateur Windows a redémarré.",
        "The desktop has not come back. Run explorer.exe from \u{201c}Run new task\u{201d}." => {
            "Le bureau n'est pas revenu. Lancez explorer.exe depuis \u{ab}\u{a0}Nouvelle tâche\u{a0}\u{bb}."
        }
        // run new task
        "Run new task" => "Nouvelle tâche",
        "A program, a folder, a document or an internet address: Windows opens it for you." => {
            "Un programme, un dossier, un document ou une adresse internet : Windows l'ouvre pour vous."
        }
        "Open" => "Ouvrir",
        "Browse…" => "Parcourir…",
        "Run" => "Lancer",
        "With administrator rights (Windows asks you first)" => "Avec les droits d'administrateur (Windows vous le demande d'abord)",
        "It will have administrator rights, like Plume Task now." => "Elle aura les droits d'administrateur, comme Plume Task en ce moment.",
        "Windows can't find \u{201c}{}\u{201d}. Check the name." => "Windows ne trouve pas \u{ab}\u{a0}{}\u{a0}\u{bb}. Vérifiez le nom.",
        "Windows could not open \u{201c}{}\u{201d}." => "Windows n'a pas pu ouvrir \u{ab}\u{a0}{}\u{a0}\u{bb}.",
        // services
        "Services" => "Services",
        "{} and {} more" => "{} et {} de plus",
        // restarting as administrator
        "Restart as administrator" => "Redémarrer en administrateur",
        "Restart as administrator?" => "Redémarrer en administrateur ?",
        "Only an administrator can change this one. Plume Task can open again with administrator rights; Windows asks you first." => {
            "Seul un administrateur peut modifier celle-ci. Plume Task peut se rouvrir avec les droits d'administrateur ; Windows vous le demande d'abord."
        }
        "Windows did not give administrator rights." => "Windows n'a pas donné les droits d'administrateur.",
        "Cancel" => "Annuler",
        "Close" => "Fermer",
        "{} was ended." => "{} a été arrêté.",
        "Windows is still closing {}." => "Windows est encore en train de fermer {}.",
        "Windows refused to end part of {}." => "Windows a refusé d'arrêter une partie de {}.",
        "Windows doesn't show where this one is." => "Windows ne montre pas où se trouve celui-ci.",
        // details
        "Program" => "Programme",
        "Process" => "Processus",
        "Processes" => "Processus",
        "Publisher" => "Éditeur",
        "PID" => "PID",
        "Parent PID" => "PID parent",
        "Started" => "Démarré",
        "Location" => "Emplacement",
        "Command line" => "Ligne de commande",
        "Threads" => "Threads",
        "Handles" => "Handles",
        "Not available" => "Non disponible",
        "Where" => "Où",
        "Entry" => "Entrée",
        "State" => "État",
        // performance
        "Windows has been running for {}  ·  {} processes  ·  {} threads" => "Windows tourne depuis {}  ·  {} processus  ·  {} threads",
        // how long Windows has been running: days, hours, minutes, seconds
        "{} d {} h {} min" => "{} j {} h {} min",
        "{} h {} min" => "{} h {} min",
        "{} min {} s" => "{} min {} s",
        "Logical processors" => "Processeurs logiques",
        "Up time" => "Temps de fonctionnement",
        "{} of {} in use" => "{} sur {} utilisés",
        "{} of {}" => "{} sur {}",
        "{} processes" => "{} processus",
        "Available" => "Disponible",
        "Committed" => "Validée",
        "Cached" => "En cache",
        "Share of the time the disks are busy" => "Part du temps où les disques travaillent",
        "Read" => "Lecture",
        "Write" => "Écriture",
        "All connected adapters" => "Toutes les cartes connectées",
        "Receive" => "Réception",
        "Send" => "Envoi",
        "Graphics card" => "Carte graphique",
        "Dedicated memory" => "Mémoire dédiée",
        "30 seconds" => "30 secondes",
        "60 seconds" => "60 secondes",
        "2 minutes" => "2 minutes",
        "Share of the time this disk is busy" => "Part du temps où ce disque travaille",
        "Free space" => "Espace libre",
        // startup
        "Programs that open by themselves when you sign in. Turning one off keeps it installed." => {
            "Les programmes qui s'ouvrent seuls à la connexion. En désactiver un le laisse installé."
        }
        "Refresh" => "Actualiser",
        "Reading the startup list…" => "Lecture de la liste de démarrage…",
        "Test mode: a test registry key and folder." => "Mode test : une clé de registre et un dossier de test.",
        "on" => "activés",
        "On" => "Activé",
        "Off" => "Désactivé",
        "Nothing starts with Windows." => "Rien ne démarre avec Windows.",
        "running, {}" => "ouvert, {}",
        "Registry, your account" => "Registre, votre compte",
        "Registry, all accounts" => "Registre, tous les comptes",
        "Startup folder" => "Dossier Démarrage",
        "Startup folder, all accounts" => "Dossier Démarrage, tous les comptes",
        "Scheduled task at sign-in" => "Tâche planifiée à la connexion",
        "This entry can't be changed here." => "Cette entrée ne peut pas être modifiée ici.",
        "Windows refused: this one needs administrator rights." => "Windows a refusé : celle-ci demande les droits d'administrateur.",
        // settings
        "Language" => "Langue",
        "Theme" => "Thème",
        "Same as Windows" => "Comme Windows",
        "Dark" => "Sombre",
        "Light" => "Clair",
        "How often the numbers are read again. Slower uses even less of the processor." => {
            "À quelle fréquence les chiffres sont relus. Plus lent sollicite encore moins le processeur."
        }
        "Fast (½ s)" => "Rapide (½ s)",
        "Normal (1 s)" => "Normale (1 s)",
        "Slow (2 s)" => "Lente (2 s)",
        "Paused" => "En pause",
        "Apps apart from background processes" => "Applications séparées des processus en arrière-plan",
        "Programs with a window come first, in their own section." => "Les programmes avec une fenêtre viennent d'abord, dans leur propre section.",
        "Plume Task itself uses {} of the processor (average of the last minute)." => {
            "Plume Task lui-même utilise {} du processeur (moyenne de la dernière minute)."
        }
        "Everything stays on this PC: Plume Task sends nothing online." => "Tout reste sur ce PC : Plume Task n'envoie rien en ligne.",
        _ => return None,
    })
}

/// Tests that read or change the language take this first: the language is one for the whole program, and tests run
/// side by side. It starts them in English.
#[cfg(test)]
pub fn test_lang() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    set("en");
    guard
}

/// A text the app shows is in the French table (and so reaches `tools/i18n` and every other language).
#[cfg(test)]
pub fn has_french(en: &str) -> bool {
    fr(en).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holes() {
        assert_eq!(fill("{} of {}", &["3", "10"]), "3 of 10");
        assert_eq!(fill("no holes", &["x"]), "no holes");
    }
}
