//! Ce que l'application explique à la personne : ce qu'un fournisseur demande avant d'ajouter un compte, et pourquoi
//! quelque chose n'a pas marché, en mots simples.

use super::i18n::{Lang, Strings};
use mail_core::{net::CertWhy, providers::Kind, trouble::Trouble};

/// A text written in English and French where it is used; another language's translation comes first when the
/// interface is in one (the generated `words_more`).
fn pair(fr: bool, en: &'static str, f: &'static str) -> &'static str {
    super::words_more::tr(en).unwrap_or(if fr { f } else { en })
}

/// `template` with each `{}` replaced, in order, by the next of `args` (for `advice`, which has no `Strings`).
fn fill(template: &str, args: &[&str]) -> String {
    let mut out = String::with_capacity(template.len() + args.iter().map(|a| a.len()).sum::<usize>());
    let mut args = args.iter();
    let mut parts = template.split("{}");
    if let Some(first) = parts.next() {
        out.push_str(first);
    }
    for part in parts {
        out.push_str(args.next().copied().unwrap_or(""));
        out.push_str(part);
    }
    out
}

/// Ce qu'il faut savoir (et faire) avant de taper le mot de passe.
pub struct Advice {
    pub title: String,
    pub steps: &'static str,
    /// Le bouton qui ouvre la page officielle (vide : il n'y en a pas).
    pub button: &'static str,
    /// Le mot de passe s'appelle autrement.
    pub field: &'static str,
}

/// Le conseil d'un fournisseur. `host` : le domaine de l'adresse, quand c'est un autre que celui du fournisseur
/// (une entreprise dont le courrier est chez lui).
pub fn advice(lang: Lang, kind: Kind, host: Option<&str>) -> Option<Advice> {
    let fr = lang == Lang::Fr;
    let name = kind.name();
    let (title, steps, button, field) = match kind {
        Kind::Gmail => (
            pair(
                fr,
                "Gmail needs an app password. Your usual password will not work.",
                "Gmail demande un mot de passe d'application. Le vôtre ne marchera pas.",
            ),
            pair(
                fr,
                "1. Turn on 2-Step Verification for your Google account, if it is not on yet.\n2. Open Google's app passwords page and make one named “Plume Mail”.\n3. Copy the 16 letters that Google shows, and paste them below.",
                "1. Activez la validation en deux étapes de votre compte Google, si ce n'est pas fait.\n2. Ouvrez la page des mots de passe d'application et créez-en un, nommé «\u{a0}Plume Mail\u{a0}».\n3. Copiez les 16 lettres que Google affiche et collez-les ci-dessous.",
            ),
            pair(fr, "Open Google's page", "Ouvrir la page de Google"),
            pair(fr, "App password (16 letters)", "Mot de passe d'application (16 lettres)"),
        ),
        Kind::ICloud => (
            pair(
                fr,
                "iCloud needs an app-specific password. Your usual password will not work.",
                "iCloud demande un mot de passe pour app. Le vôtre ne marchera pas.",
            ),
            pair(
                fr,
                "1. Sign in to account.apple.com (two-factor authentication must be on).\n2. In “Sign-In and Security”, choose “App-Specific Passwords” and make one.\n3. Copy it and paste it below, dashes included.",
                "1. Connectez-vous à account.apple.com (l'identification à deux facteurs doit être active).\n2. Dans «\u{a0}Connexion et sécurité\u{a0}», choisissez «\u{a0}Mots de passe pour apps\u{a0}» et créez-en un.\n3. Copiez-le et collez-le ci-dessous, avec ses tirets.",
            ),
            pair(fr, "Open Apple's page", "Ouvrir la page d'Apple"),
            pair(fr, "App-specific password", "Mot de passe pour app"),
        ),
        Kind::Yahoo => (
            pair(
                fr,
                "Yahoo needs an app password. Your usual password will not work.",
                "Yahoo demande un mot de passe d'application. Le vôtre ne marchera pas.",
            ),
            pair(
                fr,
                "1. Open the account security page of Yahoo and sign in.\n2. Under “External connections”, choose “Create app password”, named “Plume Mail”.\n3. Copy the password that Yahoo shows, and paste it below.",
                "1. Ouvrez la page de sécurité du compte Yahoo et connectez-vous.\n2. Sous «\u{a0}Connexions externes\u{a0}», créez un mot de passe d'application nommé «\u{a0}Plume Mail\u{a0}».\n3. Copiez le mot de passe que Yahoo affiche et collez-le ci-dessous.",
            ),
            pair(fr, "Open Yahoo's page", "Ouvrir la page de Yahoo"),
            pair(fr, "App password", "Mot de passe d'application"),
        ),
        Kind::Aol => (
            pair(fr, "AOL needs an app password. Your usual password will not work.", "AOL demande un mot de passe d'application. Le vôtre ne marchera pas."),
            pair(
                fr,
                "1. Open AOL's help page: it leads to the account security page.\n2. Choose “Generate app password”, named “Plume Mail”.\n3. Copy the password that AOL shows, and paste it below.",
                "1. Ouvrez la page d'aide d'AOL : elle mène à la sécurité du compte.\n2. Choisissez «\u{a0}Generate app password\u{a0}», nommé «\u{a0}Plume Mail\u{a0}».\n3. Copiez le mot de passe qu'AOL affiche et collez-le ci-dessous.",
            ),
            pair(fr, "Open AOL's help page", "Ouvrir l'aide d'AOL"),
            pair(fr, "App password", "Mot de passe d'application"),
        ),
        Kind::Fastmail => (
            pair(
                fr,
                "Fastmail needs an app password. Your usual password will not work.",
                "Fastmail demande un mot de passe d'application. Le vôtre ne marchera pas.",
            ),
            pair(
                fr,
                "1. Open the Privacy & Security settings of Fastmail.\n2. In “Manage app passwords and access”, make one for mail, named “Plume Mail”.\n3. Copy it and paste it below. (Basic plans do not include this access.)",
                "1. Ouvrez les réglages de sécurité («\u{a0}Privacy & Security\u{a0}») de Fastmail.\n2. Dans «\u{a0}Manage app passwords and access\u{a0}», créez-en un pour le courrier, nommé «\u{a0}Plume Mail\u{a0}».\n3. Copiez-le et collez-le ci-dessous. (Les forfaits de base n'ont pas cet accès.)",
            ),
            pair(fr, "Open Fastmail's page", "Ouvrir la page de Fastmail"),
            pair(fr, "App password", "Mot de passe d'application"),
        ),
        Kind::Gmx => (
            pair(fr, "GMX keeps mail apps out until you let them in.", "GMX refuse les applications de courrier tant que vous ne les autorisez pas."),
            pair(
                fr,
                "Sign in to GMX in your browser, open the mail settings, “POP3 & IMAP”, and turn it on. Then use your usual password here.",
                "Connectez-vous à GMX dans votre navigateur, ouvrez les réglages du courrier, «\u{a0}POP3 & IMAP\u{a0}», et activez-le. Votre mot de passe habituel convient ensuite.",
            ),
            pair(fr, "Open GMX's help", "Ouvrir l'aide de GMX"),
            "",
        ),
        Kind::Zoho => (
            pair(fr, "Zoho keeps mail apps out until you turn IMAP on.", "Zoho refuse les applications de courrier tant qu'IMAP n'est pas activé."),
            pair(
                fr,
                "In Zoho Mail, open Settings, Mail Accounts, your address, and check “IMAP Access”. With two-factor sign-in, Zoho also wants an app-specific password here. Addresses of a company use imappro.zoho.com and smtppro.zoho.com.",
                "Dans Zoho Mail, ouvrez Réglages, Comptes, votre adresse, et cochez «\u{a0}IMAP Access\u{a0}». Avec la double authentification, Zoho veut aussi un mot de passe d'application ici. Les adresses d'entreprise utilisent imappro.zoho.com et smtppro.zoho.com.",
            ),
            pair(fr, "Open Zoho's help", "Ouvrir l'aide de Zoho"),
            "",
        ),
        Kind::Proton => (
            pair(fr, "Proton Mail needs Proton Mail Bridge, running on this PC.", "Proton Mail demande Proton Mail Bridge, ouvert sur ce PC."),
            pair(
                fr,
                "1. Install Bridge from Proton and sign in to it (it needs a paid Proton plan).\n2. In Bridge, open the mailbox details.\n3. Copy the password that Bridge shows (not your Proton password), and check the two ports below.",
                "1. Installez Bridge, de Proton, et connectez-vous-y (il faut un forfait Proton payant).\n2. Dans Bridge, ouvrez les détails de la boîte.\n3. Copiez le mot de passe que Bridge affiche (pas celui de Proton) et vérifiez les deux ports ci-dessous.",
            ),
            pair(fr, "Open Proton's page", "Ouvrir la page de Proton"),
            pair(fr, "Password shown by Bridge", "Mot de passe affiché par Bridge"),
        ),
        Kind::Infomaniak => (
            pair(fr, "Infomaniak gives each device its own mail password.", "Infomaniak donne à chaque appareil son propre mot de passe."),
            pair(
                fr,
                "In the Infomaniak Manager, open your mail address, add a device and copy the password it shows. It is not the password you use to sign in to Infomaniak.",
                "Dans le Manager Infomaniak, ouvrez votre adresse, ajoutez un appareil et copiez le mot de passe affiché. Ce n'est pas celui qui vous connecte à Infomaniak.",
            ),
            pair(fr, "Open Infomaniak's page", "Ouvrir la page d'Infomaniak"),
            pair(fr, "Password of this device", "Mot de passe de cet appareil"),
        ),
        Kind::Microsoft => (
            pair(fr, "Microsoft accounts are not supported yet.", "Les comptes Microsoft ne sont pas encore pris en charge."),
            pair(
                fr,
                "Outlook.com, Hotmail, Live and Microsoft 365 only let apps in through Microsoft's own sign-in page, and Plume Mail cannot use it yet. Nothing is asked and nothing is tried. You can read this mailbox on outlook.com, and add another address here.",
                "Outlook.com, Hotmail, Live et Microsoft 365 n'ouvrent la porte que par la page de connexion de Microsoft, que Plume Mail ne sait pas encore utiliser. Rien n'est demandé, rien n'est tenté. Lisez cette boîte sur outlook.com, et ajoutez ici une autre adresse.",
            ),
            "",
            "",
        ),
        _ => return None,
    };
    // le courrier d'une entreprise, chez un fournisseur : on dit comment on le sait
    let title = match host {
        Some(h) => fill(pair(fr, "The mail of {} is at {}. {}", "Le courrier de {} est chez {}. {}"), &[h, name, title]),
        None => title.to_string(),
    };
    Some(Advice { title, steps, button, field })
}

/// Pourquoi cela n'a pas marché. `kind` : le fournisseur du compte, quand on le connaît.
pub fn trouble(s: &Strings, t: &Trouble, kind: Kind) -> String {
    let fr = s.lang == Lang::Fr;
    match t {
        Trouble::NoServer(h) => s.fill(
            pair(
                fr,
                "The server {} was not found. Check its name and your Internet connection.",
                "Le serveur {} est introuvable. Vérifiez son nom et votre connexion à Internet.",
            ),
            &[h],
        ),
        Trouble::Unreachable(h) if h == "127.0.0.1" && kind == Kind::Proton => pair(
            fr,
            "Proton Mail Bridge does not answer on this PC. Open it, then try again.",
            "Proton Mail Bridge ne répond pas sur ce PC. Ouvrez-le, puis réessayez.",
        )
        .to_string(),
        Trouble::Unreachable(h) => s.fill(
            pair(
                fr,
                "{} does not answer. Check the port and your Internet connection.",
                "{} ne répond pas. Vérifiez le port et votre connexion à Internet.",
            ),
            &[h],
        ),
        Trouble::TimedOut(h) => s.fill(
            pair(fr, "{} took too long to answer. Try again in a moment.", "{} a mis trop de temps à répondre. Réessayez dans un moment."),
            &[h],
        ),
        Trouble::Dropped(h) => s.fill(
            pair(fr, "The connection to {} was cut. Try again in a moment.", "La connexion à {} a été coupée. Réessayez dans un moment."),
            &[h],
        ),
        Trouble::MaybeSent(h) => s.fill(
            pair(
                fr,
                "The connection to {} was cut at the very end: this message may have been sent. Look in Sent before sending it again.",
                "La connexion à {} a été coupée tout à la fin : ce message est peut-être parti. Regardez dans Envoyés avant de le renvoyer.",
            ),
            &[h],
        ),
        Trouble::Certificate(h, why) => match why {
            CertWhy::Expired => s.fill(
                pair(
                    fr,
                    "The security certificate of {} has expired. Nothing was sent to it.",
                    "Le certificat de sécurité de {} a expiré. Rien ne lui a été envoyé.",
                ),
                &[h],
            ),
            CertWhy::WrongName => s.fill(
                pair(
                    fr,
                    "The security certificate that answers for {} belongs to another server. Nothing was sent to it.",
                    "Le certificat de sécurité qui répond pour {} est celui d'un autre serveur. Rien ne lui a été envoyé.",
                ),
                &[h],
            ),
            CertWhy::Untrusted => s.fill(
                pair(
                    fr,
                    "Windows does not trust the security certificate of {}. Nothing was sent to it.",
                    "Windows ne reconnaît pas le certificat de sécurité de {}. Rien ne lui a été envoyé.",
                ),
                &[h],
            ),
            CertWhy::Changed => s.fill(
                pair(
                    fr,
                    "The mail program on this PC ({}) has a new certificate. If you reinstalled it, open the account settings and save again.",
                    "Le programme de courrier de ce PC ({}) a un nouveau certificat. Si vous l'avez réinstallé, ouvrez les réglages du compte et enregistrez.",
                ),
                &[h],
            ),
        },
        Trouble::Encryption(h, _) => s.fill(
            pair(
                fr,
                "{} could not encrypt the connection, so nothing was sent to it. Check the port: usually 993 to receive, 465 or 587 to send.",
                "{} n'a pas pu chiffrer la connexion : rien ne lui a été envoyé. Vérifiez le port : souvent 993 pour recevoir, 465 ou 587 pour envoyer.",
            ),
            &[h],
        ),
        Trouble::SignIn(m) => refused(s, m, kind),
        Trouble::NoPasswords(h) => s.fill(
            pair(
                fr,
                "{} does not accept passwords from mail apps, only its own sign-in page, which Plume Mail cannot use yet.",
                "{} n'accepte pas de mot de passe des applications de courrier, seulement sa page de connexion, que Plume Mail ne sait pas encore utiliser.",
            ),
            &[h],
        ),
        Trouble::Microsoft => pair(
            fr,
            "This mailbox is at Microsoft, which only lets apps in through its own sign-in page. Plume Mail cannot use it yet. No password was sent.",
            "Cette boîte est chez Microsoft, qui n'ouvre la porte que par sa page de connexion. Plume Mail ne sait pas encore l'utiliser. Aucun mot de passe n'a été envoyé.",
        )
        .to_string(),
        Trouble::MissingPassword => pair(
            fr,
            "No password is saved for this account. Open its settings.",
            "Aucun mot de passe n'est gardé pour ce compte. Ouvrez ses réglages.",
        )
        .to_string(),
        Trouble::SignInAgain(_) => pair(
            fr,
            "Sign in to Microsoft again, in the account settings.",
            "Connectez-vous de nouveau à Microsoft, dans les réglages du compte.",
        )
        .to_string(),
        Trouble::Recipients => s.recipients_bad.to_string(),
        Trouble::NoDrafts => {
            pair(fr, "This account has no Drafts folder on its server.", "Ce compte n'a pas de dossier Brouillons sur son serveur.").to_string()
        }
        Trouble::NoSent => pair(fr, "This account has no Sent folder on its server.", "Ce compte n'a pas de dossier Envoyés sur son serveur.").to_string(),
        Trouble::Gone => pair(fr, "This message is no longer on the server.", "Ce message n'est plus sur le serveur.").to_string(),
        Trouble::Strange(m) => s.fill(
            pair(
                fr,
                "The mail server gave an answer that Plume Mail does not accept. ({})",
                "Le serveur de courrier a donné une réponse que Plume Mail n'accepte pas. ({})",
            ),
            &[m],
        ),
        Trouble::Refused(m) => s.fill(pair(fr, "The mail server said no: {}", "Le serveur de courrier a dit non : {}"), &[m]),
    }
}

/// Le nom du champ de la copie cachée, dans la boîte « Nouveau message ».
pub fn bcc(s: &Strings) -> &'static str {
    // (`pair(fr, …)` as written here is how tools/i18n finds the texts: see PAIRS in common.py)
    let fr = s.lang == Lang::Fr;
    pair(fr, "Bcc", "Cci")
}

/// Une adresse mal écrite dans la copie (Cc).
pub fn cc_bad(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "Check the “Cc” line: an address is badly written.", "Vérifiez la ligne « Cc » : une adresse est mal écrite.")
}

/// Une adresse mal écrite dans la copie cachée.
pub fn bcc_bad(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "Check the “Bcc” line: an address is badly written.", "Vérifiez la ligne « Cci » : une adresse est mal écrite.")
}

/// « Annuler » un envoi qui n'est pas encore parti.
pub fn undo(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "Undo", "Annuler")
}

/// Le texte cité d'un message : le montrer, le cacher.
pub fn show_quote(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "Show quoted text", "Afficher le texte cité")
}

pub fn hide_quote(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "Hide quoted text", "Masquer le texte cité")
}

/// Comment un message écrit en page web est affiché, en deux mots.
pub fn as_text(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "Shown as plain text", "Affiché en texte")
}

/// Ranger un message dans les archives.
pub fn archive(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "Archive", "Archiver")
}

/// Déplacer un message dans un autre dossier.
pub fn move_to(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "Move to…", "Déplacer vers…")
}

pub fn moved(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "Moved to {}.", "Déplacé vers {}.")
}

/// Les titres et les lignes de la page des réglages.
pub fn accounts(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "Accounts", "Comptes")
}

pub fn appearance(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "Appearance", "Apparence")
}

pub fn messages(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "Messages", "Messages")
}

pub fn undo_send(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "Time to undo a send", "Délai pour annuler un envoi")
}

pub fn undo_send_sub(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "The message waits on this PC, then leaves.", "Le message attend sur ce PC, puis il part.")
}

pub fn no_delay(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "None", "Aucun")
}

/// Changer les serveurs d'un compte, remplis d'après son adresse.
pub fn change(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "Change", "Modifier")
}

/// L'adresse qui écrit.
pub fn from(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "From", "De")
}

/// A file could not be written on this PC.
pub fn not_saved(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(
        fr,
        "Not saved on this PC: the disk is full, or the file is held by another program. Trying again…",
        "Pas enregistré sur ce PC : le disque est plein, ou le fichier est pris par un autre programme. Nouvel essai…",
    )
}

/// Closing the window while the message being written cannot be kept.
pub fn lost_if_closed(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(
        fr,
        "This message cannot be kept on this PC. Save it as a draft, or close again to lose it.",
        "Ce message ne peut pas être gardé sur ce PC. Gardez-le comme brouillon, ou fermez encore pour le perdre.",
    )
}

/// The message has left, its copy has not been kept (the reason follows).
pub fn no_copy(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "Sent, but its copy is not in Sent.", "Envoyé, mais sa copie n'est pas dans Envoyés.")
}

/// The accounts file is held or damaged: nothing is written over it.
pub fn accounts_unread(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(
        fr,
        "Your accounts cannot be read right now. They are still on this PC: Plume Mail keeps trying.",
        "Vos comptes ne peuvent pas être lus pour l'instant. Ils sont toujours sur ce PC : Plume Mail réessaie.",
    )
}

/// The clipboard of Windows did not take the text.
pub fn not_copied(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "The text could not be copied. Try again.", "Le texte n'a pas pu être copié. Réessayez.")
}

/// Several messages, removed for good.
pub fn delete_many(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "This cannot be undone: they leave the server.", "Sans retour possible : ils quittent le serveur.")
}

/// The button under the last message of the list.
pub fn older(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "Show older messages", "Afficher des messages plus anciens")
}

/// What several chosen messages are for.
pub fn picked_hint(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "Delete, archive, move or mark them all at once.", "Supprimez-les, archivez-les, déplacez-les ou marquez-les tous à la fois.")
}

/// A notification that does not say who wrote.
pub fn new_message(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "New message", "Nouveau message")
}

/// A notification for several messages.
pub fn new_messages(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "{} new messages", "{} nouveaux messages")
}

/// A notification: a message was refused while the window was not in front.
pub fn not_sent(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "Message not sent", "Message non envoyé")
}

/// The settings of notifications.
pub fn new_mail(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "New mail", "Nouveau courrier")
}

pub fn notices(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "Tell me when mail comes in", "M'avertir de l'arrivée du courrier")
}

pub fn notices_sub(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "With a Windows notification, when Plume Mail is not in front.", "Par une notification Windows, quand Plume Mail n'est pas devant.")
}

pub fn notice_names(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "Show the sender and the subject", "Afficher l'expéditeur et l'objet")
}

pub fn keep_running(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "Keep running when the window is closed", "Rester ouvert quand la fenêtre est fermée")
}

pub fn keep_running_sub(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "Plume Mail stays near the clock and goes on receiving mail.", "Plume Mail reste près de l'horloge et reçoit toujours le courrier.")
}

/// The menu of the icon near the clock.
pub fn open(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "Open Plume Mail", "Ouvrir Plume Mail")
}

pub fn quit(s: &Strings) -> &'static str {
    let fr = s.lang == Lang::Fr;
    pair(fr, "Quit", "Quitter")
}

/// Un mot de passe refusé : l'explication du fournisseur, plutôt que les mots de son serveur.
fn refused(s: &Strings, words: &str, kind: Kind) -> String {
    let fr = s.lang == Lang::Fr;
    match kind {
        Kind::Gmail => pair(
            fr,
            "Google refused this password. It must be an app password (16 letters), not the one you use to sign in to Gmail.",
            "Google a refusé ce mot de passe. Il faut un mot de passe d'application (16 lettres), pas celui de votre compte Gmail.",
        )
        .to_string(),
        Kind::ICloud => pair(
            fr,
            "Apple refused this password. It must be an app-specific password, not the one of your Apple account.",
            "Apple a refusé ce mot de passe. Il faut un mot de passe pour app, pas celui de votre compte Apple.",
        )
        .to_string(),
        k if k.app_password() => s.fill(
            pair(
                fr,
                "{} refused this password. It must be an app password made on its site, not your usual password.",
                "{} a refusé ce mot de passe. Il faut un mot de passe d'application fait sur son site, pas le vôtre.",
            ),
            &[k.name()],
        ),
        Kind::Proton => pair(
            fr,
            "Proton Mail Bridge refused this password. Use the one that Bridge shows for this mailbox, not your Proton password.",
            "Proton Mail Bridge a refusé ce mot de passe. Prenez celui que Bridge affiche pour cette boîte, pas celui de Proton.",
        )
        .to_string(),
        Kind::Infomaniak => pair(
            fr,
            "Infomaniak refused this password. Use the one made for this device, not the one of your Infomaniak account.",
            "Infomaniak a refusé ce mot de passe. Prenez celui fait pour cet appareil, pas celui de votre compte Infomaniak.",
        )
        .to_string(),
        Kind::Gmx | Kind::Zoho => s.fill(
            pair(
                fr,
                "{} refused the sign-in. Check the password, and that mail apps (IMAP) are allowed in its settings.",
                "{} a refusé la connexion. Vérifiez le mot de passe, et que l'accès des applications (IMAP) est permis dans ses réglages.",
            ),
            &[kind.name()],
        ),
        _ => {
            let mut text = s.sign_in_refused.to_string();
            let lower = words.to_lowercase();
            // ce que répondent les boîtes de Microsoft 365 et celles qui veulent un mot de passe d'application
            if ["login failed", "basicauth", "basic auth", "5.7.3", "5.7.139"].iter().any(|k| lower.contains(k)) {
                text.push_str(pair(
                    fr,
                    " If your company uses Microsoft 365, its mailboxes are not supported yet.",
                    " Si votre entreprise est chez Microsoft 365, ses boîtes ne sont pas encore prises en charge.",
                ));
            } else if ["application-specific", "app password", "application password"].iter().any(|k| lower.contains(k)) {
                text.push_str(pair(fr, " This server wants an app password.", " Ce serveur demande un mot de passe d'application."));
            }
            if words.is_empty() { text } else { format!("{text} ({words})") }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::i18n::strings;

    #[test]
    fn every_provider_is_explained_in_both_languages() {
        for kind in [Kind::Gmail, Kind::Yahoo, Kind::Aol, Kind::ICloud, Kind::Fastmail, Kind::Gmx, Kind::Zoho, Kind::Proton, Kind::Infomaniak, Kind::Microsoft]
        {
            for lang in [Lang::En, Lang::Fr] {
                let a = advice(lang, kind, None).unwrap();
                assert_eq!(a.button.is_empty(), kind.page().is_none(), "{kind:?}");
                assert!(!a.title.is_empty() && !a.steps.is_empty());
                assert!(advice(lang, kind, Some("contoso.example")).unwrap().title.contains("contoso.example"));
            }
            assert!(kind.has_advice());
        }
        assert!(advice(Lang::En, Kind::Other, None).is_none() && advice(Lang::En, Kind::Orange, None).is_none());
    }

    #[test]
    fn troubles_are_plain_words() {
        let all = [
            Trouble::NoServer("h".into()),
            Trouble::Unreachable("h".into()),
            Trouble::TimedOut("h".into()),
            Trouble::Dropped("h".into()),
            Trouble::MaybeSent("h".into()),
            Trouble::Certificate("h".into(), CertWhy::Untrusted),
            Trouble::Certificate("h".into(), CertWhy::Expired),
            Trouble::Certificate("h".into(), CertWhy::WrongName),
            Trouble::Certificate("h".into(), CertWhy::Changed),
            Trouble::Encryption("h".into(), "x".into()),
            Trouble::SignIn("535 no".into()),
            Trouble::NoPasswords("h".into()),
            Trouble::Microsoft,
            Trouble::MissingPassword,
            Trouble::SignInAgain(String::new()),
            Trouble::Recipients,
            Trouble::NoDrafts,
            Trouble::NoSent,
            Trouble::Gone,
            Trouble::Strange("x".into()),
            Trouble::Refused("x".into()),
        ];
        for t in &all {
            let (en, fr) = (trouble(strings(Lang::En), t, Kind::Other), trouble(strings(Lang::Fr), t, Kind::Other));
            assert!(en.len() > 15 && fr.len() > 15 && en != fr && !en.contains("{}") && !fr.contains("{}"), "{t:?}");
        }
        // les mots bruts du serveur ne se montrent pas pour un fournisseur dont on sait quoi dire
        let raw = Trouble::SignIn("Invalid credentials (Failure)".into());
        for k in [Kind::Gmail, Kind::Yahoo, Kind::ICloud, Kind::Aol, Kind::Fastmail, Kind::Proton] {
            let text = trouble(strings(Lang::En), &raw, k);
            assert!(!text.contains("Invalid") && text.contains("password"), "{text}");
        }
        assert!(trouble(strings(Lang::En), &Trouble::SignIn("LOGIN failed.".into()), Kind::Other).contains("Microsoft 365"));
    }

    /// Every text is a `pair` call with `fr`, the English and the French, the one shape `tools/i18n` reads: no English and French arms
    /// of a `match`, no `if fr { … } else { … }` outside `pair` itself.
    #[test]
    fn texts_are_pairs() {
        let code = include_str!("words.rs").split("#[cfg(test)]").next().unwrap();
        for line in code.lines() {
            let arm = line.contains(", true)") || line.contains(", false)");
            assert!(!(line.contains("(Kind::") && arm), "{line}");
            assert!(!(arm && line.contains("=>")), "{line}");
        }
        // the only choice between the two languages is the one inside `pair`
        assert_eq!(code.matches("if fr {").count(), 1);
        assert!(code.contains("super::words_more::tr(en).unwrap_or(if fr { f } else { en })"));
        assert!(code.matches("pair(").count() > 60);
    }
}
