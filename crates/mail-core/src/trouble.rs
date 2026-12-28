//! Pourquoi quelque chose n'a pas marché, sans phrase : l'interface le dit dans la langue de la personne. Seuls les
//! mots du serveur lui-même passent tels quels (nettoyés), après l'explication.

use crate::net::{CertWhy, TlsError};
use std::io;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// Ce nom de serveur n'existe pas, ou il n'y a pas de connexion à Internet.
    NoServer(String),
    /// Le serveur n'accepte pas la connexion (mauvais port, serveur arrêté, réseau coupé).
    Unreachable(String),
    TimedOut(String),
    /// La connexion s'est coupée.
    Dropped(String),
    /// The connection was cut after the whole message had been given: the server may have taken it. Sending it again
    /// could deliver it twice, so nothing does that alone.
    MaybeSent(String),
    /// Le certificat du serveur n'est pas accepté : rien ne lui a été dit.
    Certificate(String, CertWhy),
    /// Le chiffrement n'a pas pu se faire (le port attend peut-être une autre façon de commencer).
    Encryption(String, String),
    /// Le nom et le mot de passe sont refusés : les mots du serveur.
    SignIn(String),
    /// Ce serveur n'accepte pas de mot de passe (il veut une connexion par sa page).
    NoPasswords(String),
    /// Microsoft 365 ou Outlook.com : pas encore possible.
    Microsoft,
    /// Aucun mot de passe n'est gardé pour ce compte.
    MissingPassword,
    /// La connexion Microsoft ne vaut plus.
    SignInAgain(String),
    /// Une adresse manque ou est mal écrite.
    Recipients,
    /// Le compte n'a pas de dossier « Brouillons » sur son serveur.
    NoDrafts,
    /// None of the folders of the account is known as the one of sent messages.
    NoSent,
    /// Le message n'est plus sur le serveur.
    Gone,
    /// Une réponse trop grosse, ou qu'on ne comprend pas.
    Strange(String),
    /// Le serveur a dit non : ses mots.
    Refused(String),
}

impl Trouble {
    /// Une panne de réseau en parlant à `host`.
    pub fn from_io(host: &str, e: &io::Error) -> Trouble {
        use io::ErrorKind as K;
        if let Some(tls) = e.get_ref().and_then(|inner| inner.downcast_ref::<TlsError>()) {
            return match tls.certificate() {
                Some(why) => Trouble::Certificate(host.into(), why),
                None => Trouble::Encryption(host.into(), format!("0x{:08X}", tls.code)),
            };
        }
        match (e.kind(), e.raw_os_error()) {
            // le nom n'existe pas : WSAHOST_NOT_FOUND, WSATRY_AGAIN, WSANO_RECOVERY, WSANO_DATA
            (_, Some(11001..=11004)) | (K::NotFound, _) => Trouble::NoServer(host.into()),
            (K::TimedOut | K::WouldBlock, _) => Trouble::TimedOut(host.into()),
            (K::ConnectionReset | K::ConnectionAborted | K::UnexpectedEof | K::BrokenPipe, _) => Trouble::Dropped(host.into()),
            (K::InvalidData, _) => Trouble::Strange(e.to_string()),
            _ => Trouble::Unreachable(host.into()),
        }
    }

    /// Le réseau est en cause : se reconnecter, ou attendre, peut suffire.
    pub fn is_network(&self) -> bool {
        matches!(self, Trouble::NoServer(_) | Trouble::Unreachable(_) | Trouble::TimedOut(_) | Trouble::Dropped(_))
    }

    /// Réessayer tout seul ne servirait à rien (et un serveur bloque qui insiste avec un mauvais mot de passe).
    pub fn needs_the_person(&self) -> bool {
        // (un certificat refusé n'en est pas : le Wi-Fi d'un hôtel le fait, puis tout revient)
        matches!(self, Trouble::SignIn(_) | Trouble::NoPasswords(_) | Trouble::Microsoft | Trouble::MissingPassword | Trouble::SignInAgain(_))
    }
}

/// Les mots d'un serveur, montrables : sur une ligne, sans caractère de commande, pas trop longs.
pub fn words(text: &str) -> String {
    let clean = crate::message::one_line(text, 240);
    // « [AUTHENTICATIONFAILED] Invalid credentials » : l'étiquette n'apprend rien à personne
    match clean.strip_prefix('[').and_then(|r| r.split_once("] ")) {
        Some((_, rest)) if !rest.trim().is_empty() => rest.trim().to_string(),
        _ => clean,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_failures_are_sorted() {
        let of = |code: i32| Trouble::from_io("h", &io::Error::from_raw_os_error(code));
        assert_eq!(of(11001), Trouble::NoServer("h".into()));
        assert_eq!(of(10060), Trouble::TimedOut("h".into()));
        assert_eq!(of(10061), Trouble::Unreachable("h".into()));
        assert_eq!(of(10054), Trouble::Dropped("h".into()));
        assert!(of(10061).is_network() && !of(10061).needs_the_person());
        assert!(Trouble::SignIn(String::new()).needs_the_person() && !Trouble::SignIn(String::new()).is_network());
        assert_eq!(words("[AUTHENTICATIONFAILED] Invalid\r\n credentials\u{202e}"), "Invalid credentials");
        assert_eq!(words("[ALERT]"), "[ALERT]");
    }
}
