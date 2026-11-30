//! Ce que l'application explique à la personne : ce qu'un fournisseur demande avant d'ajouter un compte, et pourquoi
//! quelque chose n'a pas marché, en mots simples.

use super::i18n::{Lang, Strings};
use mail_core::{net::CertWhy, providers::Kind, trouble::Trouble};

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
    let (title, steps, button, field) = match (kind, fr) {
        (Kind::Gmail, false) => (
            "Gmail needs an app password. Your usual password will not work.",
            "1. Turn on 2-Step Verification for your Google account, if it is not on yet.\n2. Open Google's app passwords page and make one named “Plume Mail”.\n3. Copy the 16 letters that Google shows, and paste them below.",
            "Open Google's page",
            "App password (16 letters)",
        ),
        (Kind::Gmail, true) => (
            "Gmail demande un mot de passe d'application. Le vôtre ne marchera pas.",
            "1. Activez la validation en deux étapes de votre compte Google, si ce n'est pas fait.\n2. Ouvrez la page des mots de passe d'application et créez-en un, nommé «\u{a0}Plume Mail\u{a0}».\n3. Copiez les 16 lettres que Google affiche et collez-les ci-dessous.",
            "Ouvrir la page de Google",
            "Mot de passe d'application (16 lettres)",
        ),
        (Kind::ICloud, false) => (
            "iCloud needs an app-specific password. Your usual password will not work.",
            "1. Sign in to account.apple.com (two-factor authentication must be on).\n2. In “Sign-In and Security”, choose “App-Specific Passwords” and make one.\n3. Copy it and paste it below, dashes included.",
            "Open Apple's page",
            "App-specific password",
        ),
        (Kind::ICloud, true) => (
            "iCloud demande un mot de passe pour app. Le vôtre ne marchera pas.",
            "1. Connectez-vous à account.apple.com (l'identification à deux facteurs doit être active).\n2. Dans «\u{a0}Connexion et sécurité\u{a0}», choisissez «\u{a0}Mots de passe pour apps\u{a0}» et créez-en un.\n3. Copiez-le et collez-le ci-dessous, avec ses tirets.",
            "Ouvrir la page d'Apple",
            "Mot de passe pour app",
        ),
        (Kind::Yahoo, false) => (
            "Yahoo needs an app password. Your usual password will not work.",
            "1. Open the account security page of Yahoo and sign in.\n2. Under “External connections”, choose “Create app password”, named “Plume Mail”.\n3. Copy the password that Yahoo shows, and paste it below.",
            "Open Yahoo's page",
            "App password",
        ),
        (Kind::Yahoo, true) => (
            "Yahoo demande un mot de passe d'application. Le vôtre ne marchera pas.",
            "1. Ouvrez la page de sécurité du compte Yahoo et connectez-vous.\n2. Sous «\u{a0}Connexions externes\u{a0}», créez un mot de passe d'application nommé «\u{a0}Plume Mail\u{a0}».\n3. Copiez le mot de passe que Yahoo affiche et collez-le ci-dessous.",
            "Ouvrir la page de Yahoo",
            "Mot de passe d'application",
        ),
        (Kind::Aol, false) => (
            "AOL needs an app password. Your usual password will not work.",
            "1. Open AOL's help page: it leads to the account security page.\n2. Choose “Generate app password”, named “Plume Mail”.\n3. Copy the password that AOL shows, and paste it below.",
            "Open AOL's help page",
            "App password",
        ),
        (Kind::Aol, true) => (
            "AOL demande un mot de passe d'application. Le vôtre ne marchera pas.",
            "1. Ouvrez la page d'aide d'AOL : elle mène à la sécurité du compte.\n2. Choisissez «\u{a0}Generate app password\u{a0}», nommé «\u{a0}Plume Mail\u{a0}».\n3. Copiez le mot de passe qu'AOL affiche et collez-le ci-dessous.",
            "Ouvrir l'aide d'AOL",
            "Mot de passe d'application",
        ),
        (Kind::Fastmail, false) => (
            "Fastmail needs an app password. Your usual password will not work.",
            "1. Open the Privacy & Security settings of Fastmail.\n2. In “Manage app passwords and access”, make one for mail, named “Plume Mail”.\n3. Copy it and paste it below. (Basic plans do not include this access.)",
            "Open Fastmail's page",
            "App password",
        ),
        (Kind::Fastmail, true) => (
            "Fastmail demande un mot de passe d'application. Le vôtre ne marchera pas.",
            "1. Ouvrez les réglages de sécurité («\u{a0}Privacy & Security\u{a0}») de Fastmail.\n2. Dans «\u{a0}Manage app passwords and access\u{a0}», créez-en un pour le courrier, nommé «\u{a0}Plume Mail\u{a0}».\n3. Copiez-le et collez-le ci-dessous. (Les forfaits de base n'ont pas cet accès.)",
            "Ouvrir la page de Fastmail",
            "Mot de passe d'application",
        ),
        (Kind::Gmx, false) => (
            "GMX keeps mail apps out until you let them in.",
            "Sign in to GMX in your browser, open the mail settings, “POP3 & IMAP”, and turn it on. Then use your usual password here.",
            "Open GMX's help",
            "",
        ),
        (Kind::Gmx, true) => (
            "GMX refuse les applications de courrier tant que vous ne les autorisez pas.",
            "Connectez-vous à GMX dans votre navigateur, ouvrez les réglages du courrier, «\u{a0}POP3 & IMAP\u{a0}», et activez-le. Votre mot de passe habituel convient ensuite.",
            "Ouvrir l'aide de GMX",
            "",
        ),
        (Kind::Zoho, false) => (
            "Zoho keeps mail apps out until you turn IMAP on.",
            "In Zoho Mail, open Settings, Mail Accounts, your address, and check “IMAP Access”. With two-factor sign-in, Zoho also wants an app-specific password here. Addresses of a company use imappro.zoho.com and smtppro.zoho.com.",
            "Open Zoho's help",
            "",
        ),
        (Kind::Zoho, true) => (
            "Zoho refuse les applications de courrier tant qu'IMAP n'est pas activé.",
            "Dans Zoho Mail, ouvrez Réglages, Comptes, votre adresse, et cochez «\u{a0}IMAP Access\u{a0}». Avec la double authentification, Zoho veut aussi un mot de passe d'application ici. Les adresses d'entreprise utilisent imappro.zoho.com et smtppro.zoho.com.",
            "Ouvrir l'aide de Zoho",
            "",
        ),
        (Kind::Proton, false) => (
            "Proton Mail needs Proton Mail Bridge, running on this PC.",
            "1. Install Bridge from Proton and sign in to it (it needs a paid Proton plan).\n2. In Bridge, open the mailbox details.\n3. Copy the password that Bridge shows (not your Proton password), and check the two ports below.",
            "Open Proton's page",
            "Password shown by Bridge",
        ),
        (Kind::Proton, true) => (
            "Proton Mail demande Proton Mail Bridge, ouvert sur ce PC.",
            "1. Installez Bridge, de Proton, et connectez-vous-y (il faut un forfait Proton payant).\n2. Dans Bridge, ouvrez les détails de la boîte.\n3. Copiez le mot de passe que Bridge affiche (pas celui de Proton) et vérifiez les deux ports ci-dessous.",
            "Ouvrir la page de Proton",
            "Mot de passe affiché par Bridge",
        ),
        (Kind::Infomaniak, false) => (
            "Infomaniak gives each device its own mail password.",
            "In the Infomaniak Manager, open your mail address, add a device and copy the password it shows. It is not the password you use to sign in to Infomaniak.",
            "Open Infomaniak's page",
            "Password of this device",
        ),
        (Kind::Infomaniak, true) => (
            "Infomaniak donne à chaque appareil son propre mot de passe.",
            "Dans le Manager Infomaniak, ouvrez votre adresse, ajoutez un appareil et copiez le mot de passe affiché. Ce n'est pas celui qui vous connecte à Infomaniak.",
            "Ouvrir la page d'Infomaniak",
            "Mot de passe de cet appareil",
        ),
        (Kind::Microsoft, false) => (
            "Microsoft accounts are not supported yet.",
            "Outlook.com, Hotmail, Live and Microsoft 365 only let apps in through Microsoft's own sign-in page, and Plume Mail cannot use it yet. Nothing is asked and nothing is tried. You can read this mailbox on outlook.com, and add another address here.",
            "",
            "",
        ),
        (Kind::Microsoft, true) => (
            "Les comptes Microsoft ne sont pas encore pris en charge.",
            "Outlook.com, Hotmail, Live et Microsoft 365 n'ouvrent la porte que par la page de connexion de Microsoft, que Plume Mail ne sait pas encore utiliser. Rien n'est demandé, rien n'est tenté. Lisez cette boîte sur outlook.com, et ajoutez ici une autre adresse.",
            "",
            "",
        ),
        _ => return None,
    };
    // le courrier d'une entreprise, chez un fournisseur : on dit comment on le sait
    let title = match host {
        Some(h) if fr => format!("Le courrier de {h} est chez {name}. {title}"),
        Some(h) => format!("The mail of {h} is at {name}. {title}"),
        None => title.to_string(),
    };
    Some(Advice { title, steps, button, field })
}

/// Pourquoi cela n'a pas marché. `kind` : le fournisseur du compte, quand on le connaît.
pub fn trouble(s: &Strings, t: &Trouble, kind: Kind) -> String {
    let fr = s.lang == Lang::Fr;
    let say = |en: &str, f: &str, arg: &str| s.fill(if fr { f } else { en }, &[arg]);
    match t {
        Trouble::NoServer(h) => say(
            "The server {} was not found. Check its name and your Internet connection.",
            "Le serveur {} est introuvable. Vérifiez son nom et votre connexion à Internet.",
            h,
        ),
        Trouble::Unreachable(h) if h == "127.0.0.1" && kind == Kind::Proton => say(
            "Proton Mail Bridge does not answer on this PC. Open it, then try again.{}",
            "Proton Mail Bridge ne répond pas sur ce PC. Ouvrez-le, puis réessayez.{}",
            "",
        ),
        Trouble::Unreachable(h) => {
            say("{} does not answer. Check the port and your Internet connection.", "{} ne répond pas. Vérifiez le port et votre connexion à Internet.", h)
        }
        Trouble::TimedOut(h) => say("{} took too long to answer. Try again in a moment.", "{} a mis trop de temps à répondre. Réessayez dans un moment.", h),
        Trouble::Dropped(h) => say("The connection to {} was cut. Try again in a moment.", "La connexion à {} a été coupée. Réessayez dans un moment.", h),
        Trouble::Certificate(h, why) => match why {
            CertWhy::Expired => say(
                "The security certificate of {} has expired. Nothing was sent to it.",
                "Le certificat de sécurité de {} a expiré. Rien ne lui a été envoyé.",
                h,
            ),
            CertWhy::WrongName => say(
                "The security certificate that answers for {} belongs to another server. Nothing was sent to it.",
                "Le certificat de sécurité qui répond pour {} est celui d'un autre serveur. Rien ne lui a été envoyé.",
                h,
            ),
            CertWhy::Untrusted => say(
                "Windows does not trust the security certificate of {}. Nothing was sent to it.",
                "Windows ne reconnaît pas le certificat de sécurité de {}. Rien ne lui a été envoyé.",
                h,
            ),
            CertWhy::Changed => say(
                "The mail program on this PC ({}) has a new certificate. If you reinstalled it, open the account settings and save again.",
                "Le programme de courrier de ce PC ({}) a un nouveau certificat. Si vous l'avez réinstallé, ouvrez les réglages du compte et enregistrez.",
                h,
            ),
        },
        Trouble::Encryption(h, _) => say(
            "{} could not encrypt the connection, so nothing was sent to it. Check the port: usually 993 to receive, 465 or 587 to send.",
            "{} n'a pas pu chiffrer la connexion : rien ne lui a été envoyé. Vérifiez le port : souvent 993 pour recevoir, 465 ou 587 pour envoyer.",
            h,
        ),
        Trouble::SignIn(m) => refused(s, m, kind),
        Trouble::NoPasswords(h) => say(
            "{} does not accept passwords from mail apps, only its own sign-in page, which Plume Mail cannot use yet.",
            "{} n'accepte pas de mot de passe des applications de courrier, seulement sa page de connexion, que Plume Mail ne sait pas encore utiliser.",
            h,
        ),
        Trouble::Microsoft => say(
            "This mailbox is at Microsoft, which only lets apps in through its own sign-in page. Plume Mail cannot use it yet. No password was sent.{}",
            "Cette boîte est chez Microsoft, qui n'ouvre la porte que par sa page de connexion. Plume Mail ne sait pas encore l'utiliser. Aucun mot de passe n'a été envoyé.{}",
            "",
        ),
        Trouble::MissingPassword => {
            say("No password is saved for this account. Open its settings.{}", "Aucun mot de passe n'est gardé pour ce compte. Ouvrez ses réglages.{}", "")
        }
        Trouble::SignInAgain(_) => {
            say("Sign in to Microsoft again, in the account settings.{}", "Connectez-vous de nouveau à Microsoft, dans les réglages du compte.{}", "")
        }
        Trouble::Recipients => s.recipients_bad.to_string(),
        Trouble::NoDrafts => say("This account has no Drafts folder on its server.{}", "Ce compte n'a pas de dossier Brouillons sur son serveur.{}", ""),
        Trouble::Gone => say("This message is no longer on the server.{}", "Ce message n'est plus sur le serveur.{}", ""),
        Trouble::Strange(m) => say(
            "The mail server gave an answer that Plume Mail does not accept. ({})",
            "Le serveur de courrier a donné une réponse que Plume Mail n'accepte pas. ({})",
            m,
        ),
        Trouble::Refused(m) => say("The mail server said no: {}", "Le serveur de courrier a dit non : {}", m),
    }
}

/// Un mot de passe refusé : l'explication du fournisseur, plutôt que les mots de son serveur.
fn refused(s: &Strings, words: &str, kind: Kind) -> String {
    let fr = s.lang == Lang::Fr;
    match (kind, fr) {
        (Kind::Gmail, false) => "Google refused this password. It must be an app password (16 letters), not the one you use to sign in to Gmail.".into(),
        (Kind::Gmail, true) => "Google a refusé ce mot de passe. Il faut un mot de passe d'application (16 lettres), pas celui de votre compte Gmail.".into(),
        (Kind::ICloud, false) => "Apple refused this password. It must be an app-specific password, not the one of your Apple account.".into(),
        (Kind::ICloud, true) => "Apple a refusé ce mot de passe. Il faut un mot de passe pour app, pas celui de votre compte Apple.".into(),
        (k, false) if k.app_password() => {
            format!("{} refused this password. It must be an app password made on its site, not your usual password.", k.name())
        }
        (k, true) if k.app_password() => {
            format!("{} a refusé ce mot de passe. Il faut un mot de passe d'application fait sur son site, pas le vôtre.", k.name())
        }
        (Kind::Proton, false) => "Proton Mail Bridge refused this password. Use the one that Bridge shows for this mailbox, not your Proton password.".into(),
        (Kind::Proton, true) => "Proton Mail Bridge a refusé ce mot de passe. Prenez celui que Bridge affiche pour cette boîte, pas celui de Proton.".into(),
        (Kind::Infomaniak, false) => "Infomaniak refused this password. Use the one made for this device, not the one of your Infomaniak account.".into(),
        (Kind::Infomaniak, true) => "Infomaniak a refusé ce mot de passe. Prenez celui fait pour cet appareil, pas celui de votre compte Infomaniak.".into(),
        (Kind::Gmx | Kind::Zoho, false) => {
            format!("{} refused the sign-in. Check the password, and that mail apps (IMAP) are allowed in its settings.", kind.name())
        }
        (Kind::Gmx | Kind::Zoho, true) => {
            format!("{} a refusé la connexion. Vérifiez le mot de passe, et que l'accès des applications (IMAP) est permis dans ses réglages.", kind.name())
        }
        _ => {
            let mut text = s.sign_in_refused.to_string();
            let lower = words.to_lowercase();
            // ce que répondent les boîtes de Microsoft 365 et celles qui veulent un mot de passe d'application
            if ["login failed", "basicauth", "basic auth", "5.7.3", "5.7.139"].iter().any(|k| lower.contains(k)) {
                text.push_str(if fr {
                    " Si votre entreprise est chez Microsoft 365, ses boîtes ne sont pas encore prises en charge."
                } else {
                    " If your company uses Microsoft 365, its mailboxes are not supported yet."
                });
            } else if ["application-specific", "app password", "application password"].iter().any(|k| lower.contains(k)) {
                text.push_str(if fr { " Ce serveur demande un mot de passe d'application." } else { " This server wants an app password." });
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
}
