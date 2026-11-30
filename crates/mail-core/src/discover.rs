//! Trouver les serveurs d'un domaine qu'on ne connaît pas, sans rien confier à personne d'autre que lui :
//!
//! - son DNS dit qui reçoit son courrier (Microsoft 365, Google, Apple…) ;
//! - le domaine lui-même peut publier ses réglages (« autoconfig ») : on les lit en HTTPS, à son adresse à lui
//!   seulement, sans suivre de renvoi ailleurs et sans donner l'adresse de la personne. Ils lui sont montrés, et ne
//!   servent que si elle le veut.

use crate::{
    net::{Conn, Endpoint, Security, is_this_pc},
    providers,
};
use std::{
    io::{Read, Write},
    time::{Duration, Instant},
};

/// Ce qu'un domaine publie : (serveur, port, protection) pour recevoir et pour envoyer, et d'où cela vient.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Published {
    pub imap: (String, u16, Security),
    pub smtp: (String, u16, Security),
    /// Le nom du site qui l'a dit.
    pub source: String,
}

/// Les serveurs qui reçoivent le courrier d'un domaine, dans l'ordre de préférence. Bloque le temps de la réponse.
pub fn mx(domain: &str) -> Vec<String> {
    // essais automatiques : jamais de vraie question au DNS ; « domaine=serveur,domaine=serveur »
    #[cfg(feature = "test-hook")]
    if std::env::var_os("PLUME_MAIL_PROFILE").is_some() {
        let list = std::env::var("PLUME_MAIL_TEST_MX").unwrap_or_default();
        return list.split(',').filter_map(|e| e.split_once('=')).filter(|(d, _)| *d == domain).map(|(_, h)| h.to_string()).collect();
    }
    if domain.is_empty() {
        return vec![];
    }
    use windows::{
        Win32::NetworkManagement::Dns::{DNS_QUERY_STANDARD, DNS_RECORDA, DNS_TYPE_MX, DnsFree, DnsFreeRecordList, DnsQuery_W},
        core::PCWSTR,
    };
    let name: Vec<u16> = domain.encode_utf16().chain(Some(0)).collect();
    let mut found: Vec<(u16, String)> = vec![];
    unsafe {
        let mut list: *mut DNS_RECORDA = std::ptr::null_mut();
        if DnsQuery_W(PCWSTR(name.as_ptr()), DNS_TYPE_MX, DNS_QUERY_STANDARD, None, &mut list, None).is_err() || list.is_null() {
            return vec![];
        }
        let mut at = list;
        // la réponse est une liste chaînée ; quelques dizaines d'entrées au plus nous suffisent
        for _ in 0..64 {
            if at.is_null() {
                break;
            }
            let r = &*at;
            // DnsQuery_W remplit des chaînes larges : le champ a la même place que dans la version A
            let exchange = PCWSTR(r.Data.MX.pNameExchange.0 as *const u16);
            if r.wType == DNS_TYPE_MX.0
                && !exchange.is_null()
                && let Ok(host) = exchange.to_string()
            {
                found.push((r.Data.MX.wPreference, host));
            }
            at = r.pNext;
        }
        DnsFree(Some(list as *const _), DnsFreeRecordList);
    }
    found.sort();
    found.into_iter().map(|(_, h)| h).collect()
}

/// Ce que le domaine publie à sa propre adresse, en HTTPS. Bloque (une quinzaine de secondes au plus).
pub fn autoconfig(domain: &str) -> Option<Published> {
    if domain.is_empty() {
        return None;
    }
    let start = Instant::now();
    for (host, path) in [(format!("autoconfig.{domain}"), "/mail/config-v1.1.xml"), (domain.to_string(), "/.well-known/autoconfig/mail/config-v1.1.xml")] {
        if start.elapsed() > Duration::from_secs(15) {
            break;
        }
        if let Some(body) = get(&host, path)
            && let Some(found) = read(&body, domain, &host)
        {
            return Some(found);
        }
    }
    None
}

/// Une page en HTTPS (port 443, certificat vérifié, aucun renvoi suivi), 64 Ko au plus. None : elle n'y est pas.
fn get(host: &str, path: &str) -> Option<String> {
    #[cfg(feature = "test-hook")]
    if std::env::var_os("PLUME_MAIL_PROFILE").is_some() {
        // essais automatiques : le site est joué par un serveur de ce PC
        let port = std::env::var("PLUME_MAIL_TEST_AUTOCONFIG").ok()?.parse().ok()?;
        return fetch(&Endpoint::new("localhost", port, Security::Tls), host, path);
    }
    fetch(&Endpoint::new(host, 443, Security::Tls), host, path)
}

fn fetch(server: &Endpoint, host: &str, path: &str) -> Option<String> {
    const MOST: usize = 64 * 1024;
    let mut conn = Conn::connect(server).ok()?;
    conn.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nAccept: text/xml, application/xml\r\nUser-Agent: Plume Mail\r\nConnection: close\r\n\r\n");
    conn.write_all(request.as_bytes()).and_then(|_| conn.flush()).ok()?;
    let (mut raw, mut chunk, start) = (Vec::new(), [0u8; 8192], Instant::now());
    while raw.len() < MOST && start.elapsed() < Duration::from_secs(8) {
        match conn.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => raw.extend_from_slice(&chunk[..n]),
        }
        // la fin du document suffit : certains serveurs ne ferment pas
        if raw.windows(15).any(|w| w == b"</clientConfig>") {
            break;
        }
    }
    let text = String::from_utf8_lossy(&raw).into_owned();
    let (head, body) = text.split_once("\r\n\r\n")?;
    (head.split_whitespace().nth(1) == Some("200")).then(|| body.to_string())
}

/// Le texte d'un élément simple : `<hostname>imap.example.com</hostname>`.
fn element<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find('<')? + start;
    Some(xml[start..end].trim())
}

/// Le premier serveur utilisable de cette sorte : un vrai nom, un port, une connexion chiffrée, un mot de passe.
fn one(xml: &str, tag: &str, kind: &str, domain: &str) -> Option<(String, u16, Security)> {
    let open = format!("<{tag} ");
    let mut rest = xml;
    while let Some(i) = rest.find(&open) {
        rest = &rest[i + open.len()..];
        let end = rest.find(&format!("</{tag}>")).unwrap_or(rest.len());
        let block = &rest[..end];
        rest = &rest[end..];
        let attributes = block.split('>').next().unwrap_or_default();
        if !attributes.contains(&format!("\"{kind}\"")) {
            continue;
        }
        let Some(host) = element(block, "hostname") else { continue };
        let host = host.replace("%EMAILDOMAIN%", domain).to_lowercase();
        let Some(port) = element(block, "port").and_then(|p| p.parse::<u16>().ok()).filter(|p| *p > 0) else { continue };
        let security = match element(block, "socketType") {
            Some("SSL") => Security::Tls,
            Some("STARTTLS") => Security::StartTls,
            // jamais une connexion en clair, quoi qu'en dise le site
            _ => continue,
        };
        // un nom de serveur public, pas un chiffre ni ce PC
        if providers::domain(&format!("x@{host}")).is_empty() || is_this_pc(&host) || host.split('.').all(|l| l.bytes().all(|b| b.is_ascii_digit())) {
            continue;
        }
        return Some((host, port, security));
    }
    None
}

/// Lit un document « autoconfig ».
pub fn read(xml: &str, domain: &str, source: &str) -> Option<Published> {
    Some(Published { imap: one(xml, "incomingServer", "imap", domain)?, smtp: one(xml, "outgoingServer", "smtp", domain)?, source: source.to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<?xml version="1.0"?><clientConfig version="1.1"><emailProvider id="example.com">
<incomingServer type="pop3"><hostname>pop.example.com</hostname><port>995</port><socketType>SSL</socketType></incomingServer>
<incomingServer type="imap"><hostname>imap.example.com</hostname><port>143</port><socketType>plain</socketType></incomingServer>
<incomingServer type="imap"><hostname>imap.%EMAILDOMAIN%</hostname><port>993</port><socketType>SSL</socketType><username>%EMAILADDRESS%</username></incomingServer>
<outgoingServer type="smtp"><hostname> SMTP.example.com </hostname><port>587</port><socketType>STARTTLS</socketType></outgoingServer>
</emailProvider></clientConfig>"#;

    #[test]
    fn a_published_configuration() {
        let found = read(XML, "example.com", "autoconfig.example.com").unwrap();
        assert_eq!(found.imap, ("imap.example.com".into(), 993, Security::Tls));
        assert_eq!(found.smtp, ("smtp.example.com".into(), 587, Security::StartTls));
        // jamais une connexion en clair, une adresse en chiffres, ce PC, un port absurde, un nom piégé
        for (from, to) in [
            ("SSL</socketType><username>", "plain</socketType><username>"),
            ("imap.%EMAILDOMAIN%", "10.0.0.1"),
            ("imap.%EMAILDOMAIN%", "127.0.0.1"),
            ("imap.%EMAILDOMAIN%", "localhost"),
            ("imap.%EMAILDOMAIN%", "evil.example/\r\nA1 LOGIN"),
            ("<port>993</port>", "<port>99999</port>"),
            ("STARTTLS", "none"),
        ] {
            assert_eq!(read(&XML.replace(from, to), "example.com", "x"), None, "{to}");
        }
        for odd in ["", "<", "<incomingServer ", "<incomingServer type=\"imap\">", "<incomingServer type=\"imap\"><hostname>", "é<hostname>é"] {
            assert_eq!(read(odd, "example.com", "x"), None);
        }
    }

    /// À la main seulement (`cargo test -p mail-core -- --ignored`) : pose une vraie question au DNS de Windows.
    #[test]
    #[ignore]
    fn the_dns_of_windows_answers() {
        assert_eq!(providers::of_mx(&mx("gmail.com")), providers::Kind::Gmail);
        assert_eq!(providers::of_mx(&mx("hotmail.com")), providers::Kind::Microsoft);
        assert!(mx("no-such-name.invalid").is_empty());
        println!("{:?} {:?}", mx("gmail.com"), mx("example.com"));
    }

    #[test]
    fn random_documents_never_break_it() {
        let mut rng = crate::fuzz::Rng::new(7);
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(400) {
            let mangled = rng.mangle(XML.as_bytes());
            let _ = read(&String::from_utf8_lossy(&mangled), "example.com", "x");
        }
    }
}
