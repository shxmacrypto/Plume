//! La connexion à un serveur de courrier : TCP, puis TLS par Windows lui-même (SChannel). Les certificats sont
//! vérifiés par Windows, avec ses autorités de confiance ; rien n'est embarqué ni à tenir à jour.

use schannel::{
    cert_context::{CertContext, HashAlgorithm},
    schannel_cred::{Direction, Protocol, SchannelCred},
    tls_stream::{Builder, HandshakeError, TlsStream},
};
use std::{
    io::{self, Read, Write},
    net::{TcpStream, ToSocketAddrs},
    time::Duration,
};

/// Comment la connexion est protégée.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Security {
    /// Chiffrée dès le premier octet (ports 993 et 465).
    Tls,
    /// Commencée en clair, chiffrée avant de s'identifier (ports 143 et 587).
    StartTls,
    /// Jamais chiffrée : seulement pour un serveur d'essai sur ce PC.
    Plain,
}

impl Security {
    pub fn name(self) -> &'static str {
        match self {
            Security::Tls => "tls",
            Security::StartTls => "starttls",
            Security::Plain => "plain",
        }
    }

    pub fn parse(name: &str) -> Security {
        match name {
            "starttls" => Security::StartTls,
            // jamais dans une version publiée : un fichier de comptes modifié ne peut pas éteindre le chiffrement
            "plain" if cfg!(any(test, feature = "test-hook")) => Security::Plain,
            _ => Security::Tls,
        }
    }
}

const CONNECT: Duration = Duration::from_secs(15);
const PATIENCE: Duration = Duration::from_secs(60);

/// Un serveur et la façon de lui parler.
#[derive(Clone, Copy, Debug)]
pub struct Endpoint<'a> {
    pub host: &'a str,
    pub port: u16,
    pub security: Security,
    /// L'empreinte du certificat à retrouver, pour un serveur de ce PC (voir `is_this_pc`) ; vide sinon.
    pub pin: &'a str,
    /// Retenir l'empreinte du certificat d'un serveur de ce PC, au lieu de l'exiger : seulement quand la personne
    /// ajoute son compte.
    pub learn: bool,
}

impl<'a> Endpoint<'a> {
    pub fn new(host: &'a str, port: u16, security: Security) -> Endpoint<'a> {
        Endpoint { host, port, security, pin: "", learn: false }
    }
}

/// L'adresse de ce PC lui-même, écrite en chiffres : celle de Proton Mail Bridge et des programmes du même genre.
/// Rien n'y passe par le réseau, et leur certificat n'est signé par personne : on retient le sien à l'ajout du
/// compte, et c'est le seul accepté ensuite.
pub fn is_this_pc(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "::1")
}

/// Une panne de chiffrement, avec le code de Windows.
#[derive(Debug)]
pub struct TlsError {
    pub code: u32,
    text: String,
}

impl TlsError {
    /// Pourquoi le certificat est refusé, si c'est de cela qu'il s'agit.
    pub fn certificate(&self) -> Option<CertWhy> {
        Some(match self.code {
            0x800B_0101 | 0x8009_0328 => CertWhy::Expired,
            0x800B_010F | 0x8009_0322 => CertWhy::WrongName,
            PIN_CHANGED => CertWhy::Changed,
            0x800B_0000..=0x800B_FFFF | 0x8009_0325 | 0x8009_0327 | 0x8009_6004 => CertWhy::Untrusted,
            _ => return None,
        })
    }
}

impl std::fmt::Display for TlsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}

impl std::error::Error for TlsError {}

/// Pourquoi un certificat est refusé.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CertWhy {
    Expired,
    WrongName,
    Untrusted,
    /// Le serveur de ce PC n'a plus le certificat retenu à l'ajout du compte.
    Changed,
}

/// Le code (à nous) d'un certificat qui n'est pas celui retenu.
const PIN_CHANGED: u32 = 0xE000_0001;

fn fingerprint(cert: &CertContext) -> Option<String> {
    Some(cert.fingerprint(HashAlgorithm::sha256()).ok()?.iter().map(|b| format!("{b:02x}")).collect())
}

/// La connexion, chiffrée ou pas encore.
pub enum Conn {
    Plain(TcpStream),
    Tls(Box<TlsStream<TcpStream>>),
    /// Essais : tout ce que le « serveur » dira, sans réseau (des milliers d'essais ne prennent pas de port).
    #[cfg(test)]
    Said(io::Cursor<Vec<u8>>),
}

impl Conn {
    /// Ouvre la connexion TCP (sans rien dire encore au serveur).
    pub fn open(host: &str, port: u16) -> io::Result<Conn> {
        let mut last = io::Error::new(io::ErrorKind::NotFound, format!("{host}: no address"));
        for addr in (host, port).to_socket_addrs()? {
            match TcpStream::connect_timeout(&addr, CONNECT) {
                Ok(tcp) => {
                    tcp.set_read_timeout(Some(PATIENCE))?;
                    tcp.set_write_timeout(Some(PATIENCE))?;
                    let _ = tcp.set_nodelay(true);
                    return Ok(Conn::Plain(tcp));
                }
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    /// Passe en TLS (1.2 au moins). Le certificat du serveur doit porter son nom et être reconnu par Windows.
    pub fn secure(self, server: &Endpoint) -> io::Result<Conn> {
        let Conn::Plain(tcp) = self else { return Ok(self) };
        let cred = SchannelCred::builder().enabled_protocols(&[Protocol::Tls12, Protocol::Tls13]).acquire(Direction::Outbound)?;
        let mut builder = Builder::new();
        builder.domain(server.host);
        if is_this_pc(server.host) {
            let (pin, learn) = (server.pin.to_string(), server.learn);
            builder.verify_callback(move |seen| {
                let Err(refused) = seen.result() else { return Ok(()) };
                if learn {
                    return Ok(());
                }
                let print = seen.chain().and_then(|c| c.get(0)).and_then(|c| fingerprint(&c)).unwrap_or_default();
                match pin.is_empty() {
                    true => Err(refused),
                    false if print == pin => Ok(()),
                    false => Err(io::Error::from_raw_os_error(PIN_CHANGED as i32)),
                }
            });
        }
        // Essais automatiques : le serveur d'essai de ce PC a un certificat que personne n'a signé.
        #[cfg(any(test, feature = "test-hook"))]
        if std::env::var_os("PLUME_MAIL_TEST_TRUST").is_some() && server.host == "localhost" {
            builder.verify_callback(|_| Ok(()));
        }
        use io::ErrorKind::{ConnectionAborted, ConnectionReset, TimedOut, UnexpectedEof, WouldBlock};
        match builder.connect(cred, tcp) {
            Ok(tls) => Ok(Conn::Tls(Box::new(tls))),
            // une panne du réseau pendant la poignée de main reste une panne du réseau
            Err(HandshakeError::Failure(e)) if matches!(e.kind(), TimedOut | WouldBlock | ConnectionReset | ConnectionAborted | UnexpectedEof) => Err(e),
            Err(HandshakeError::Failure(e)) => {
                let code = e.raw_os_error().unwrap_or(0) as u32;
                Err(io::Error::new(io::ErrorKind::InvalidData, TlsError { code, text: format!("{}: {e}", server.host) }))
            }
            // le délai de lecture est passé au milieu de la poignée de main
            Err(HandshakeError::Interrupted(_)) => Err(io::Error::new(TimedOut, format!("{}: no answer", server.host))),
        }
    }

    /// Ouvre la connexion comme le veut le serveur (pour StartTls, elle reste en clair : au protocole de demander
    /// le chiffrement, puis d'appeler `secure`).
    pub fn connect(server: &Endpoint) -> io::Result<Conn> {
        let conn = Conn::open(server.host, server.port)?;
        if server.security == Security::Tls { conn.secure(server) } else { Ok(conn) }
    }

    /// L'empreinte du certificat du serveur (vide : connexion en clair).
    pub fn certificate(&self) -> String {
        match self {
            Conn::Plain(_) => String::new(),
            #[cfg(test)]
            Conn::Said(_) => String::new(),
            Conn::Tls(s) => s.peer_certificate().ok().and_then(|c| fingerprint(&c)).unwrap_or_default(),
        }
    }

    /// Combien attendre une réponse avant d'abandonner la lecture (elle peut reprendre ensuite, rien n'est perdu).
    pub fn set_read_timeout(&self, wait: Option<Duration>) -> io::Result<()> {
        match self {
            Conn::Plain(s) => s.set_read_timeout(wait),
            #[cfg(test)]
            Conn::Said(_) => Ok(()),
            Conn::Tls(s) => s.get_ref().set_read_timeout(wait),
        }
    }

    /// L'attente habituelle d'une réponse.
    pub fn be_patient(&self) {
        let _ = self.set_read_timeout(Some(PATIENCE));
    }

    /// Un mot de passe peut y passer : la connexion est chiffrée, ou c'est un essai avec un serveur de ce PC.
    pub fn may_carry_secrets(&self) -> bool {
        match self {
            Conn::Tls(_) => true,
            #[cfg(test)]
            Conn::Said(_) => true,
            Conn::Plain(s) => cfg!(any(test, feature = "test-hook")) && s.peer_addr().is_ok_and(|a| a.ip().is_loopback()),
        }
    }
}

impl Read for Conn {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Conn::Plain(s) => s.read(buf),
            #[cfg(test)]
            Conn::Said(s) => s.read(buf),
            Conn::Tls(s) => s.read(buf),
        }
    }
}

impl Write for Conn {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Conn::Plain(s) => s.write(buf),
            #[cfg(test)]
            Conn::Said(_) => Ok(buf.len()),
            Conn::Tls(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Conn::Plain(s) => s.flush(),
            #[cfg(test)]
            Conn::Said(_) => Ok(()),
            Conn::Tls(s) => s.flush(),
        }
    }
}

/// Base64 (pour s'identifier et pour les pièces jointes).
pub fn base64(data: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            out.push(if k <= chunk.len() { ABC[(n >> (18 - 6 * k) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// L'inverse de `base64` ; ce qui n'en est pas est sauté.
pub fn unbase64(text: &str) -> Vec<u8> {
    let (mut out, mut bits, mut count) = (Vec::with_capacity(text.len() / 4 * 3), 0u32, 0);
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        bits = (bits << 6) | v as u32;
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    out
}

/// Ce que le serveur attend pour s'identifier par nom et mot de passe (SASL PLAIN).
pub fn sasl_plain(user: &str, password: &str) -> String {
    base64(format!("\0{user}\0{password}").as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_text() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64("été".as_bytes()), "w6l0w6k=");
        assert_eq!((unbase64("w6l0w6k="), unbase64("Zm9vYmFy"), unbase64("")), ("été".as_bytes().to_vec(), b"foobar".to_vec(), vec![]));
        assert_eq!(sasl_plain("sam", "p@ss"), base64(b"\0sam\0p@ss"));
        assert_eq!((Security::parse("starttls"), Security::parse("plain"), Security::parse("?")), (Security::StartTls, Security::Plain, Security::Tls));
    }

    #[test]
    fn refused_certificates_are_named() {
        let why = |code| TlsError { code, text: String::new() }.certificate();
        assert_eq!(why(0x800B_0109), Some(CertWhy::Untrusted));
        assert_eq!(why(0x800B_0101), Some(CertWhy::Expired));
        assert_eq!(why(0x800B_010F), Some(CertWhy::WrongName));
        assert_eq!(why(PIN_CHANGED), Some(CertWhy::Changed));
        assert_eq!(why(0x8009_0331), None);
        assert!(is_this_pc("127.0.0.1") && !is_this_pc("localhost") && !is_this_pc("127.0.0.1.example.com"));
    }
}
