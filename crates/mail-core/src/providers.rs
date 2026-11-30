//! Les fournisseurs de courrier connus : leurs serveurs (relevés dans leur documentation officielle en novembre 2026),
//! et ce qu'ils demandent à la place du mot de passe habituel.

use crate::net::Security;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Gmail,
    Yahoo,
    Aol,
    ICloud,
    Fastmail,
    Gmx,
    Zoho,
    Proton,
    Infomaniak,
    Orange,
    Free,
    Bell,
    /// Outlook.com, Hotmail, Live, MSN, Microsoft 365.
    Microsoft,
    /// Aucun de ceux-là.
    Other,
}

/// Les serveurs d'un fournisseur.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Servers {
    pub imap: (&'static str, u16, Security),
    pub smtp: (&'static str, u16, Security),
}

const TLS: Security = Security::Tls;
const START: Security = Security::StartTls;

const fn servers(imap: &'static str, smtp: (&'static str, u16, Security)) -> Servers {
    Servers { imap: (imap, 993, TLS), smtp }
}

impl Kind {
    /// Les serveurs de ce fournisseur, quand on les connaît par lui seul.
    pub fn servers(self) -> Option<Servers> {
        Some(match self {
            // support.google.com/mail/answer/7126229
            Kind::Gmail => servers("imap.gmail.com", ("smtp.gmail.com", 465, TLS)),
            // help.yahoo.com/kb/SLN4075.html
            Kind::Yahoo => servers("imap.mail.yahoo.com", ("smtp.mail.yahoo.com", 465, TLS)),
            // help.aol.com : « Use POP or IMAP to sync AOL Mail »
            Kind::Aol => servers("imap.aol.com", ("smtp.aol.com", 465, TLS)),
            // support.apple.com/102525
            Kind::ICloud => servers("imap.mail.me.com", ("smtp.mail.me.com", 587, START)),
            // fastmail.help/hc/articles/1500000278342
            Kind::Fastmail => servers("imap.fastmail.com", ("smtp.fastmail.com", 465, TLS)),
            // support.gmx.com/pop-imap/imap/server.html
            Kind::Gmx => servers("imap.gmx.com", ("mail.gmx.com", 587, START)),
            // zoho.com/mail/help/imap-access.html (comptes personnels)
            Kind::Zoho => servers("imap.zoho.com", ("smtp.zoho.com", 465, TLS)),
            // proton.me/support : Proton Mail Bridge, sur ce PC
            Kind::Proton => Servers { imap: ("127.0.0.1", 1143, START), smtp: ("127.0.0.1", 1025, START) },
            // infomaniak.com/support/faq/468
            Kind::Infomaniak => servers("mail.infomaniak.com", ("mail.infomaniak.com", 587, START)),
            // assistance.orange.fr
            Kind::Orange => servers("imap.orange.fr", ("smtp.orange.fr", 465, TLS)),
            // assistance.free.fr/articles/609
            Kind::Free => servers("imap.free.fr", ("smtp.free.fr", 587, START)),
            // support.bell.ca : « Manually update Bell mail program settings »
            Kind::Bell => servers("imap.bell.net", ("smtphm.sympatico.ca", 587, START)),
            Kind::Microsoft => servers("outlook.office365.com", ("smtp-mail.outlook.com", 587, START)),
            Kind::Other => return None,
        })
    }

    /// Le mot de passe habituel y est refusé : il faut un mot de passe d'application.
    pub fn app_password(self) -> bool {
        matches!(self, Kind::Gmail | Kind::Yahoo | Kind::Aol | Kind::ICloud | Kind::Fastmail)
    }

    /// Il y a quelque chose à savoir avant de taper le mot de passe.
    pub fn has_advice(self) -> bool {
        self.app_password() || matches!(self, Kind::Gmx | Kind::Zoho | Kind::Proton | Kind::Infomaniak | Kind::Microsoft)
    }

    /// La page officielle où faire ce qu'il faut (un mot de passe d'application, activer l'accès).
    pub fn page(self) -> Option<&'static str> {
        Some(match self {
            Kind::Gmail => "https://myaccount.google.com/apppasswords",
            Kind::Yahoo => "https://login.yahoo.com/account/security",
            Kind::Aol => "https://help.aol.com/articles/create-and-manage-app-password",
            Kind::ICloud => "https://account.apple.com",
            Kind::Fastmail => "https://app.fastmail.com/settings/security",
            Kind::Gmx => "https://support.gmx.com/pop-imap/imap/server.html",
            Kind::Zoho => "https://www.zoho.com/mail/help/imap-access.html",
            Kind::Proton => "https://proton.me/mail/bridge",
            Kind::Infomaniak => "https://manager.infomaniak.com",
            Kind::Orange | Kind::Free | Kind::Bell | Kind::Microsoft | Kind::Other => return None,
        })
    }

    /// Le nom du fournisseur, tel qu'on le montre.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Gmail => "Google",
            Kind::Yahoo => "Yahoo",
            Kind::Aol => "AOL",
            Kind::ICloud => "Apple",
            Kind::Fastmail => "Fastmail",
            Kind::Gmx => "GMX",
            Kind::Zoho => "Zoho",
            Kind::Proton => "Proton",
            Kind::Infomaniak => "Infomaniak",
            Kind::Orange => "Orange",
            Kind::Free => "Free",
            Kind::Bell => "Bell",
            Kind::Microsoft => "Microsoft",
            Kind::Other => "",
        }
    }
}

/// Le domaine d'une adresse, en minuscules (vide : il n'y en a pas, ou pas un vrai).
pub fn domain(email: &str) -> String {
    let d = email.trim().rsplit_once('@').map_or("", |(_, d)| d).to_lowercase();
    let label =
        |l: &str| !l.is_empty() && l.len() <= 63 && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') && !l.starts_with('-') && !l.ends_with('-');
    if d.len() <= 253 && d.contains('.') && d.split('.').all(label) { d } else { String::new() }
}

#[rustfmt::skip]
const LIVE: [&str; 28] = [
    "com", "fr", "ca", "co.uk", "nl", "be", "it", "de", "se", "no", "dk", "at", "ie", "cn", "jp", "com.au", "com.mx", "com.ar", "com.pt", "hk", "in", "ru",
    "cl", "co.za", "com.my", "com.ph", "com.sg", "co.kr",
];

/// Le fournisseur d'une adresse, d'après son domaine.
pub fn of_domain(domain: &str) -> Kind {
    match domain {
        "gmail.com" | "googlemail.com" => Kind::Gmail,
        "ymail.com" | "rocketmail.com" => Kind::Yahoo,
        "aol.com" | "aim.com" => Kind::Aol,
        "icloud.com" | "me.com" | "mac.com" => Kind::ICloud,
        "fastmail.com" | "fastmail.fm" => Kind::Fastmail,
        "gmx.com" | "gmx.fr" | "gmx.us" | "gmx.co.uk" => Kind::Gmx,
        "zoho.com" | "zohomail.com" => Kind::Zoho,
        "proton.me" | "protonmail.com" | "protonmail.ch" | "pm.me" => Kind::Proton,
        "ik.me" | "ikmail.com" | "etik.com" => Kind::Infomaniak,
        "orange.fr" | "wanadoo.fr" => Kind::Orange,
        "free.fr" => Kind::Free,
        "bell.net" | "sympatico.ca" => Kind::Bell,
        "msn.com" | "windowslive.com" | "passport.com" => Kind::Microsoft,
        d => match d.split_once('.') {
            Some(("outlook" | "hotmail", _)) => Kind::Microsoft,
            Some(("live", tld)) if LIVE.contains(&tld) => Kind::Microsoft,
            Some(("yahoo", _)) if !d.ends_with(".jp") => Kind::Yahoo,
            _ => Kind::Other,
        },
    }
}

/// `host` est-il `domain`, ou un nom qui en dépend ?
fn under(host: &str, domain: &str) -> bool {
    host == domain || host.strip_suffix(domain).is_some_and(|rest| rest.ends_with('.'))
}

/// Le fournisseur d'après le nom d'un serveur de réception ou d'envoi.
pub fn of_server(host: &str) -> Kind {
    let h = host.trim().trim_end_matches('.').to_lowercase();
    let any = |list: &[&str]| list.iter().any(|d| under(&h, d));
    if any(&["outlook.com", "office365.com", "office.com", "hotmail.com", "live.com", "partner.outlook.cn"]) {
        Kind::Microsoft
    } else if any(&["gmail.com", "googlemail.com"]) {
        Kind::Gmail
    } else if any(&["mail.yahoo.com"]) {
        Kind::Yahoo
    } else if any(&["imap.aol.com", "smtp.aol.com", "export.imap.aol.com"]) {
        Kind::Aol
    } else if any(&["mail.me.com"]) {
        Kind::ICloud
    } else if any(&["fastmail.com"]) {
        Kind::Fastmail
    } else if any(&["gmx.com", "gmx.net"]) {
        Kind::Gmx
    } else if any(&["zoho.com", "zoho.eu"]) {
        Kind::Zoho
    } else if any(&["infomaniak.com"]) {
        Kind::Infomaniak
    } else {
        Kind::Other
    }
}

/// Le fournisseur qui reçoit le courrier d'un domaine, d'après les serveurs que son DNS annonce (MX).
pub fn of_mx(hosts: &[String]) -> Kind {
    for host in hosts {
        let h = host.trim_end_matches('.').to_lowercase();
        let any = |list: &[&str]| list.iter().any(|d| under(&h, d));
        let kind = if any(&["protection.outlook.com", "mx.microsoft", "outlook.com"]) {
            Kind::Microsoft
        } else if any(&["google.com", "googlemail.com"]) {
            Kind::Gmail
        } else if any(&["mail.icloud.com"]) {
            Kind::ICloud
        } else if any(&["messagingengine.com"]) {
            Kind::Fastmail
        } else if any(&["yahoodns.net"]) {
            Kind::Yahoo
        } else if any(&["protonmail.ch"]) {
            Kind::Proton
        } else if any(&["infomaniak.ch", "infomaniak.com"]) {
            Kind::Infomaniak
        } else {
            continue;
        };
        return kind;
    }
    Kind::Other
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn providers_of_addresses() {
        for (email, kind) in [
            ("sam@gmail.com", Kind::Gmail),
            ("sam@GMAIL.com ", Kind::Gmail),
            ("sam@yahoo.co.uk", Kind::Yahoo),
            ("sam@yahoo.co.jp", Kind::Other),
            ("sam@icloud.com", Kind::ICloud),
            ("sam@hotmail.co.uk", Kind::Microsoft),
            ("sam@outlook.com.br", Kind::Microsoft),
            ("sam@live.ca", Kind::Microsoft),
            ("sam@live.example", Kind::Other),
            ("sam@msn.com", Kind::Microsoft),
            ("sam@videotron.ca", Kind::Other),
            ("sam@sympatico.ca", Kind::Bell),
            ("sam@notgmail.com", Kind::Other),
            ("sam", Kind::Other),
        ] {
            assert_eq!(of_domain(&domain(email)), kind, "{email}");
        }
        for bad in ["a@b", "a@", "a@-x.com", "a@x..com", "a@x.com/../y", "a@exa mple.com", "a@[127.0.0.1]", "a@é.com"] {
            assert_eq!(domain(bad), "", "{bad}");
        }
    }

    #[test]
    fn providers_of_servers() {
        assert_eq!(of_server("outlook.office365.com"), Kind::Microsoft);
        assert_eq!(of_server("SMTP.Office365.com."), Kind::Microsoft);
        assert_eq!(of_server("imap.gmail.com"), Kind::Gmail);
        assert_eq!(of_server("imap.notgmail.com"), Kind::Other);
        assert_eq!(of_server("office365.com.evil.example"), Kind::Other);
        let mx = |h: &str| of_mx(&[h.to_string()]);
        assert_eq!(mx("contoso-com.mail.protection.outlook.com"), Kind::Microsoft);
        assert_eq!(mx("contoso-com.a-b1.mx.microsoft."), Kind::Microsoft);
        assert_eq!(mx("ASPMX.L.GOOGLE.COM"), Kind::Gmail);
        assert_eq!(mx("smtp.google.com"), Kind::Gmail);
        assert_eq!(mx("mx01.mail.icloud.com"), Kind::ICloud);
        assert_eq!(mx("mail.example.com"), Kind::Other);
        assert_eq!(of_mx(&["mx.other.example".into(), "in1-smtp.messagingengine.com".into()]), Kind::Fastmail);
        // tout ce qui a une page l'a en https, chez le fournisseur lui-même
        for k in [Kind::Gmail, Kind::Yahoo, Kind::Aol, Kind::ICloud, Kind::Fastmail, Kind::Gmx, Kind::Zoho, Kind::Proton, Kind::Infomaniak] {
            assert!(k.page().is_some_and(|p| p.starts_with("https://")) && k.has_advice() && k.servers().is_some(), "{k:?}");
        }
        assert!(Kind::Other.page().is_none() && Kind::Other.servers().is_none());
    }
}
