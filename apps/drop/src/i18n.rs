//! English and French. The window is written in English; `tr` gives the French when Plume speaks French (the
//! setting, otherwise Plume's choice, otherwise Windows').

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
    if !french() {
        return en;
    }
    match en {
        "Send to your phone" => "Envoyer vers votre téléphone",
        "Scan with your phone" => "Scannez avec votre téléphone",
        "Open the camera and point it at the code. Same Wi-Fi, nothing to install." => {
            "Ouvrez l'appareil photo et visez le code. Même Wi-Fi, rien à installer."
        }
        "Copy link" => "Copier le lien",
        "Copied" => "Copié",
        "New code" => "Nouveau code",
        "The first time, Windows Firewall may ask whether Plume Drop can use the network: allow it on private networks." => {
            "La première fois, le Pare-feu Windows peut demander si Plume Drop peut utiliser le réseau : autorisez-le sur les réseaux privés."
        }
        "Not on a network" => "Pas de réseau",
        "Connect this PC to Wi-Fi or Ethernet." => "Connectez ce PC au Wi-Fi ou à un câble réseau.",
        "Can't start" => "Démarrage impossible",
        "Ready" => "Prêt",
        "Drop files here" => "Déposez des fichiers ici",
        "Phones that are connected can save them." => "Les téléphones connectés peuvent les enregistrer.",
        "Send files…" => "Envoyer des fichiers…",
        "Send text…" => "Envoyer un texte…",
        "Text or link for your phone" => "Texte ou lien pour votre téléphone",
        "Send" => "Envoyer",
        "Cancel" => "Annuler",
        "Devices" => "Appareils",
        "No device yet. Scan the code to connect one." => "Aucun appareil. Scannez le code pour en connecter un.",
        "Connected" => "Connecté",
        "Not connected" => "Non connecté",
        "Waiting for your OK" => "Attend votre accord",
        "Disconnect" => "Déconnecter",
        "Forget" => "Oublier",
        "History" => "Historique",
        "Clear" => "Effacer",
        "Nothing sent or received yet." => "Rien d'envoyé ni de reçu pour l'instant.",
        "from {}" => "de {}",
        "to phones" => "vers les téléphones",
        "Offered" => "Proposé",
        "saved by {}" => "enregistré par {}",
        "Received" => "Reçu",
        "Failed" => "Échec",
        "Sent" => "Envoyé",
        "Open" => "Ouvrir",
        "Show in folder" => "Afficher dans le dossier",
        "Copy" => "Copier",
        "Stop" => "Retirer",
        "{} wants to connect" => "{} veut se connecter",
        "Allow it to send files to this PC and to save what you share. It is asked only once per device." => {
            "Autorisez-le à envoyer des fichiers vers ce PC et à enregistrer ce que vous partagez. Ce n'est demandé qu'une fois par appareil."
        }
        "Allow" => "Autoriser",
        "Refuse" => "Refuser",
        "Settings" => "Réglages",
        "Back" => "Retour",
        "Received files" => "Fichiers reçus",
        "Change…" => "Modifier…",
        "Open folder" => "Ouvrir le dossier",
        "Received text" => "Texte reçu",
        "Copy it to the clipboard" => "Le copier dans le presse-papiers",
        "Received links" => "Liens reçus",
        "Open them in the browser" => "Les ouvrir dans le navigateur",
        "Language" => "Langue",
        "System" => "Système",
        "Security" => "Sécurité",
        "Phones need the code in the QR code, and your OK the first time. New code makes every phone scan again." => {
            "Les téléphones ont besoin du code du QR code, et de votre accord la première fois. Nouveau code oblige chaque téléphone à scanner de nouveau."
        }
        "About" => "À propos",
        "Phones talk straight to this PC on your Wi-Fi. Nothing goes through the internet, no account." => {
            "Les téléphones parlent directement à ce PC sur votre Wi-Fi. Rien ne passe par internet, sans compte."
        }
        "Choose where received files go" => "Choisir où vont les fichiers reçus",
        "Choose files to send" => "Choisir les fichiers à envoyer",
        "Text copied to the clipboard" => "Texte copié dans le presse-papiers",
        "Link received" => "Lien reçu",
        "New code: phones must scan again" => "Nouveau code : les téléphones doivent scanner de nouveau",
        "{} disconnected" => "{} déconnecté",
        "1 file offered to your phones" => "1 fichier proposé à vos téléphones",
        "{} files offered to your phones" => "{} fichiers proposés à vos téléphones",
        "Offered to your phones" => "Proposé à vos téléphones",
        "Received {}" => "Reçu : {}",
        "Not enough free space on this PC for {} ({})" => "Pas assez d'espace libre sur ce PC pour {} ({})",
        "Address" => "Adresse",
        "now" => "à l'instant",
        "{} min ago" => "il y a {} min",
        "Today" => "Aujourd'hui",
        "No device yet" => "Aucun appareil",
        "Scan the code with your phone's camera to connect it." => "Scannez le code avec l'appareil photo du téléphone pour le connecter.",
        "Nothing yet" => "Rien pour l'instant",
        "Files, text and links you send or receive show up here." => "Les fichiers, textes et liens envoyés ou reçus apparaissent ici.",
        "Where files go, what happens to text and links, and the language." => "Où vont les fichiers, ce que deviennent les textes et les liens, et la langue.",
        "{} offered to your phones, as one ZIP file" => "{} proposé à vos téléphones, en un seul fichier ZIP",
        "{} is empty: nothing to send." => "{} est vide : rien à envoyer.",
        "{} is too big to send as one folder. Send the folders inside it instead." => {
            "{} est trop grand pour être envoyé en un seul dossier. Envoyez plutôt les dossiers qu'il contient."
        }
        "Some items in {} are left out: links, or files that can't be read." => {
            "Certains éléments de {} sont laissés de côté : des liens, ou des fichiers illisibles."
        }
        "Can't read {}" => "Impossible de lire {}",
        "Only {} files can be offered at once. Left out: {}. Send their folder instead." => {
            "{} fichiers au plus à la fois. Laissés de côté : {}. Envoyez plutôt leur dossier."
        }
        "If Windows Firewall asks, allow private networks." => "Si le Pare-feu Windows demande, autorisez les réseaux privés.",
        "or paste copied files with Ctrl+V" => "ou collez des fichiers copiés avec Ctrl+V",
        "Receiving from {}" => "Réception depuis {}",
        "{} files received" => "{} fichiers reçus",
        "Send again" => "Renvoyer",
        "Remove from history" => "Retirer de l'historique",
        "Waiting for {} to come back" => "En attente du retour de {}",
        "Can't save {}: the folder for received files can't be opened" => "Impossible d'enregistrer {} : le dossier des fichiers reçus ne s'ouvre pas",
        _ => en,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holes() {
        assert_eq!(fill("{} of {}", &["3", "10"]), "3 of 10");
        assert_eq!(fill("no holes", &["x"]), "no holes");
        assert_eq!(fill("{} wants", &[]), " wants");
    }

    #[test]
    fn french_texts() {
        set("fr");
        assert_eq!(tr("Allow"), "Autoriser");
        assert_eq!(tr("not translated"), "not translated");
        // what is said about a folder sent from the PC
        for en in [
            "{} offered to your phones, as one ZIP file",
            "{} is empty: nothing to send.",
            "{} is too big to send as one folder. Send the folders inside it instead.",
            "Some items in {} are left out: links, or files that can't be read.",
            "Can't read {}",
            "Only {} files can be offered at once. Left out: {}. Send their folder instead.",
        ] {
            assert!(tr(en) != en && tr(en).contains("{}"), "{en}");
        }
        // the holes in the same order in French
        let left = "Only {} files can be offered at once. Left out: {}. Send their folder instead.";
        assert!(fill(tr(left), &["60", "10"]).starts_with("60 fichiers au plus") && fill(tr(left), &["60", "10"]).contains("côté : 10."));
        set("en");
        assert_eq!(tr("Allow"), "Allow");
    }
}
