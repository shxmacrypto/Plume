//! L'envoi d'un message (SMTP) : se connecter, s'identifier, donner l'expéditeur, les destinataires, le message.

use crate::{
    net::{Conn, Endpoint, Security, base64, sasl_plain},
    trouble::{Trouble, words},
};
use std::{
    io::{self, Read, Write},
    sync::atomic::{AtomicU64, AtomicUsize, Ordering},
    time::{Duration, Instant},
};

/// Bytes of messages given to the servers since the start, and the messages given whole whose answer is still awaited.
static GIVEN: AtomicU64 = AtomicU64::new(0);
static AWAITED: AtomicUsize = AtomicUsize::new(0);

/// How far the messages being sent have gone: (bytes given so far, one is given whole and waits for its answer). A
/// window that closes looks at it to know whether waiting still makes sense.
pub fn progress() -> (u64, bool) {
    (GIVEN.load(Ordering::Relaxed), AWAITED.load(Ordering::Relaxed) > 0)
}

/// Ce que le serveur a refusé, ou la panne de réseau.
pub type Result<T> = std::result::Result<T, Trouble>;

/// Une réponse plus longue que cela n'en est pas une.
const REPLY_MAX: usize = 64 * 1024;
const REPLY_WAIT: Duration = Duration::from_secs(5 * 60);
/// The answer that follows a whole message: a server may read a large attachment through before it says yes (RFC 5321
/// asks for ten minutes of patience here).
const LAST_WAIT: Duration = Duration::from_secs(10 * 60);
/// A message leaves by pieces of this size, so that its progress can be seen.
const PIECE: usize = 32 * 1024;

struct Smtp<'a> {
    host: &'a str,
    conn: Conn,
    buf: Vec<u8>,
}

impl Smtp<'_> {
    /// Une réponse du serveur : son code et son texte (toutes ses lignes).
    fn reply(&mut self) -> io::Result<(u16, String)> {
        self.reply_within(REPLY_WAIT)
    }

    fn reply_within(&mut self, most: Duration) -> io::Result<(u16, String)> {
        let mut text = String::new();
        let start = Instant::now();
        loop {
            // une ligne entière
            let end = loop {
                if let Some(end) = self.buf.iter().position(|&b| b == b'\n') {
                    break end;
                }
                if self.buf.len() + text.len() > REPLY_MAX {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "the server answered too much"));
                }
                if start.elapsed() > most {
                    return Err(io::Error::new(io::ErrorKind::TimedOut, "the server took too long"));
                }
                let mut chunk = [0u8; 4096];
                let n = self.conn.read(&mut chunk)?;
                if n == 0 {
                    return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "the server closed the connection"));
                }
                self.buf.extend_from_slice(&chunk[..n]);
            };
            let line: Vec<u8> = self.buf.drain(..=end).collect();
            let line = String::from_utf8_lossy(&line).trim_end().to_string();
            let code = line.get(..3).and_then(|c| c.parse().ok()).unwrap_or(0);
            text.push_str(line.get(4..).unwrap_or_default());
            // « 250-... » : d'autres lignes suivent ; « 250 ... » : c'est la dernière
            if line.as_bytes().get(3) != Some(&b'-') {
                return Ok((code, text));
            }
            text.push('\n');
            if text.len() > REPLY_MAX {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "the server answered too much"));
            }
        }
    }

    fn io(&self, e: io::Error) -> Trouble {
        Trouble::from_io(self.host, &e)
    }

    fn write(&mut self, data: &[u8]) -> Result<()> {
        self.conn.write_all(data).and_then(|_| self.conn.flush()).map_err(|e| self.io(e))
    }

    /// Envoie une ligne et attend une réponse dont le code commence par `want` (2 : accepté, 3 : continuez).
    fn say(&mut self, line: &str, want: u16) -> Result<String> {
        self.write(format!("{line}\r\n").as_bytes())?;
        self.expect(want)
    }

    fn expect(&mut self, want: u16) -> Result<String> {
        let (code, text) = self.reply().map_err(|e| self.io(e))?;
        if code / 100 == want { Ok(text) } else { Err(Trouble::Refused(words(&format!("{code} {text}")))) }
    }
}

/// Le nom sous lequel ce PC se présente : rien qui le désigne (« [127.0.0.1] » est permis par la norme).
const HELLO: &str = "EHLO [127.0.0.1]";

/// Le serveur d'envoi et de quoi s'y identifier (`user` vide : sans identification).
pub struct Server<'a> {
    pub endpoint: Endpoint<'a>,
    pub user: &'a str,
    pub password: &'a str,
    /// `password` est un jeton du fournisseur (XOAUTH2), pas un mot de passe.
    pub bearer: bool,
}

/// Se connecte et s'identifie : le serveur est prêt à recevoir un message.
fn open<'a>(server: &Server<'a>) -> Result<Smtp<'a>> {
    let conn = Conn::connect(&server.endpoint).map_err(|e| Trouble::from_io(server.endpoint.host, &e))?;
    open_over(conn, server)
}

fn open_over<'a>(conn: Conn, server: &Server<'a>) -> Result<Smtp<'a>> {
    let Server { endpoint, user, password, bearer } = *server;
    let host = endpoint.host;
    let io = |e: io::Error| Trouble::from_io(host, &e);
    let mut smtp = Smtp { host, conn, buf: Vec::new() };
    smtp.expect(2)?;
    let mut features = smtp.say(HELLO, 2)?;
    if endpoint.security == Security::StartTls {
        // un serveur qui ne propose pas de chiffrer n'aura ni mot de passe ni message
        smtp.say("STARTTLS", 2).map_err(|e| if e.is_network() { e } else { Trouble::Encryption(host.into(), "STARTTLS".into()) })?;
        // quelqu'un sur le chemin aurait glissé des réponses en clair pour qu'elles comptent une fois chiffré
        if !smtp.buf.is_empty() {
            return Err(Trouble::Encryption(host.into(), "STARTTLS".into()));
        }
        // rien de ce qui a été reçu en clair ne compte plus
        let Smtp { conn, .. } = smtp;
        smtp = Smtp { host, conn: conn.secure(&endpoint).map_err(io)?, buf: Vec::new() };
        features = smtp.say(HELLO, 2)?;
    }
    if user.is_empty() {
        return Ok(smtp);
    }
    // le mot de passe ne part jamais sur une connexion en clair, sauf vers un serveur d'essai de ce PC
    if !smtp.conn.may_carry_secrets() {
        return Err(Trouble::Encryption(host.into(), String::new()));
    }
    if bearer {
        let line = format!("AUTH XOAUTH2 {}\r\n", crate::oauth::xoauth2(user, password));
        smtp.write(line.as_bytes())?;
        let (code, text) = smtp.reply().map_err(io)?;
        if code == 334 {
            // le refus s'explique d'abord ; une ligne vide, et vient le code final
            let _ = smtp.say("", 5);
            return Err(Trouble::SignIn("535".into()));
        }
        if code / 100 != 2 {
            return Err(Trouble::SignIn(words(&format!("{code} {text}"))));
        }
        return Ok(smtp);
    }
    let auth = features.lines().find(|l| l.to_ascii_uppercase().starts_with("AUTH")).unwrap_or_default().to_ascii_uppercase();
    let says = |what: &str| auth.split([' ', '=']).any(|w| w == what);
    if !auth.is_empty() && !says("PLAIN") && !says("LOGIN") {
        return Err(Trouble::NoPasswords(host.into()));
    }
    let signed = if says("PLAIN") || !says("LOGIN") {
        smtp.say(&format!("AUTH PLAIN {}", sasl_plain(user, password)), 2)
    } else {
        smtp.say("AUTH LOGIN", 3).and_then(|_| smtp.say(&base64(user.as_bytes()), 3)).and_then(|_| smtp.say(&base64(password.as_bytes()), 2))
    };
    match signed {
        // « 4.. » : le serveur est occupé ; « 5.. » : c'est non
        Err(Trouble::Refused(m)) if m.starts_with('5') => Err(Trouble::SignIn(m)),
        Err(e) => Err(e),
        Ok(_) => Ok(smtp),
    }
}

/// S'identifie, sans rien envoyer. Renvoie l'empreinte du certificat du serveur.
pub fn check(server: &Server) -> Result<String> {
    let mut smtp = open(server)?;
    let print = smtp.conn.certificate();
    let _ = smtp.conn.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = smtp.say("QUIT", 2);
    Ok(print)
}

/// Envoie un message. `from` et `to` : les adresses seules (l'enveloppe) ; `message` : en-têtes et corps.
pub fn send(server: &Server, from: &str, to: &[String], message: &[u8]) -> Result<()> {
    if to.is_empty() || to.iter().map(String::as_str).chain([from]).any(|a| a.chars().any(|c| c.is_control() || c == '<' || c == '>')) {
        return Err(Trouble::Recipients);
    }
    deliver(open(server)?, from, to, message)
}

fn deliver(mut smtp: Smtp, from: &str, to: &[String], message: &[u8]) -> Result<()> {
    smtp.say(&format!("MAIL FROM:<{from}>"), 2)?;
    for rcpt in to {
        smtp.say(&format!("RCPT TO:<{rcpt}>"), 2)?;
    }
    smtp.say("DATA", 3)?;
    // une ligne qui commence par un point en reçoit un second : seul, il marquerait la fin du message
    let mut body = Vec::with_capacity(message.len() + 64);
    for line in message.split_inclusive(|&b| b == b'\n') {
        if line.starts_with(b".") {
            body.push(b'.');
        }
        body.extend_from_slice(line);
    }
    if !body.ends_with(b"\r\n") {
        body.extend_from_slice(b"\r\n");
    }
    for piece in body.chunks(PIECE) {
        smtp.write(piece)?;
        GIVEN.fetch_add(piece.len() as u64, Ordering::Relaxed);
    }
    // until this line has left, the server has nothing: a cut before it is a message not sent. After it, no one can
    // tell, unless the server answers
    let host = smtp.host;
    AWAITED.fetch_add(1, Ordering::Relaxed);
    let _ = smtp.conn.set_read_timeout(Some(LAST_WAIT));
    let answer = smtp.write(b".\r\n").and_then(|_| smtp.reply_within(LAST_WAIT).map_err(|e| smtp.io(e)));
    AWAITED.fetch_sub(1, Ordering::Relaxed);
    match answer {
        Ok((code, _)) if code / 100 == 2 => {}
        // a clear no: the message has not left
        Ok((code, text)) if matches!(code / 100, 4 | 5) => return Err(Trouble::Refused(words(&format!("{code} {text}")))),
        _ => return Err(Trouble::MaybeSent(host.to_string())),
    }
    // le message est parti : ce qui suit ne peut plus en faire un envoi manqué, ni faire attendre
    let _ = smtp.conn.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = smtp.say("QUIT", 2);
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
        sync::mpsc,
    };

    /// Un serveur d'envoi de théâtre : il accepte tout (sauf le destinataire « nobody ») et rend ce qu'il a reçu.
    pub(crate) fn stage(auth_line: &'static str) -> (u16, mpsc::Receiver<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut w = stream;
            let mut seen = vec![];
            w.write_all(b"220 stage ready\r\n").unwrap();
            let mut data = false;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    break;
                }
                let line = line.trim_end_matches(['\r', '\n']).to_string();
                seen.push(line.clone());
                if data {
                    if line == "." {
                        data = false;
                        w.write_all(b"250 queued\r\n").unwrap();
                    }
                    continue;
                }
                let upper = line.to_ascii_uppercase();
                let reply = if upper.starts_with("EHLO") {
                    format!("250-stage\r\n250-SIZE 1000000\r\n250-{auth_line}\r\n250 8BITMIME\r\n")
                } else if upper.starts_with("AUTH LOGIN") {
                    "334 VXNlcm5hbWU6\r\n".into()
                } else if upper.starts_with("AUTH PLAIN") {
                    if line.ends_with(&sasl_plain("sam", "pw")) { "235 ok\r\n".into() } else { "535 5.7.8 Authentication credentials invalid\r\n".into() }
                } else if line == base64(b"sam") {
                    "334 UGFzc3dvcmQ6\r\n".into()
                } else if line == base64(b"pw") {
                    "235 ok\r\n".into()
                } else if upper.starts_with("RCPT TO:<NOBODY@") {
                    "550 5.1.1 No such user here\r\n".into()
                } else if upper.starts_with("DATA") {
                    data = true;
                    "354 go\r\n".into()
                } else if upper.starts_with("QUIT") {
                    w.write_all(b"221 bye\r\n").unwrap();
                    break;
                } else {
                    "250 ok\r\n".into()
                };
                w.write_all(reply.as_bytes()).unwrap();
            }
            let _ = tx.send(seen);
        });
        (port, rx)
    }

    fn server(port: u16, password: &'static str) -> Server<'static> {
        Server { endpoint: Endpoint::new("127.0.0.1", port, Security::Plain), user: "sam", password, bearer: false }
    }

    #[test]
    fn sends_a_message() {
        let (port, seen) = stage("AUTH PLAIN LOGIN");
        let message = b"Subject: Hi\r\n\r\nLine one\r\n.hidden dot\r\n..two\r\nlast";
        send(&server(port, "pw"), "sam@example.com", &["ann@example.com".into(), "bob@example.com".into()], message).unwrap();
        let seen = seen.recv().unwrap();
        assert_eq!(seen[0], "EHLO [127.0.0.1]");
        assert!(seen[1].starts_with("AUTH PLAIN "));
        assert_eq!(&seen[2..5], ["MAIL FROM:<sam@example.com>", "RCPT TO:<ann@example.com>", "RCPT TO:<bob@example.com>"]);
        // les points en début de ligne sont doublés, le message finit par un point seul
        assert_eq!(&seen[5..], ["DATA", "Subject: Hi", "", "Line one", "..hidden dot", "...two", "last", ".", "QUIT"]);
    }

    #[test]
    fn older_login_and_refusals() {
        let (port, seen) = stage("AUTH LOGIN");
        send(&server(port, "pw"), "sam@example.com", &["ann@example.com".into()], b"x\r\n").unwrap();
        assert_eq!(&seen.recv().unwrap()[1..4], ["AUTH LOGIN", base64(b"sam").as_str(), base64(b"pw").as_str()]);
        // un mauvais mot de passe, un destinataire inconnu : le message du serveur revient tel quel
        let (port, _) = stage("AUTH PLAIN");
        let refused = send(&server(port, "wrong"), "sam@example.com", &["ann@example.com".into()], b"x\r\n").unwrap_err();
        assert!(matches!(&refused, Trouble::SignIn(m) if m.starts_with("535") && m.contains("credentials invalid")), "{refused:?}");
        let (port, _) = stage("AUTH PLAIN");
        let unknown = send(&server(port, "pw"), "sam@example.com", &["nobody@example.com".into()], b"x\r\n").unwrap_err();
        assert!(matches!(&unknown, Trouble::Refused(m) if m.contains("No such user")), "{unknown:?}");
        assert!(send(&Server { user: "", ..server(1, "") }, "a@b.c", &[], b"x").is_err());
        assert_eq!(send(&server(1, ""), "a@b.c", &["x@y.z>\r\nRCPT TO:<evil@y.z".into()], b"x"), Err(Trouble::Recipients));
        // s'identifier sans rien envoyer
        let (port, seen) = stage("AUTH PLAIN");
        assert_eq!(check(&server(port, "pw")), Ok(String::new()));
        assert!(!seen.recv().unwrap().iter().any(|l| l.starts_with("MAIL") || l.starts_with("DATA")));
        // un serveur qui n'accepte pas de mot de passe n'en reçoit pas
        let (port, seen) = stage("AUTH XOAUTH2");
        assert_eq!(check(&server(port, "pw")), Err(Trouble::NoPasswords("127.0.0.1".into())));
        assert!(!seen.recv().unwrap().iter().any(|l| l.contains(&base64(b"\0sam\0pw"))));
    }
}

/// What becomes of a message whose server is slow, or goes away, once it has been given whole.
#[cfg(test)]
mod patience {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
    };

    /// A server that takes everything, then waits before its last answer (None: it hangs up without one). `cut`: it hangs
    /// up in the middle of the message.
    fn slow(wait: Duration, last: Option<&'static str>, cut: bool) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut w, _) = listener.accept().unwrap();
            let reader = BufReader::new(w.try_clone().unwrap());
            w.write_all(b"220 hi\r\n").unwrap();
            let mut data = false;
            for line in reader.lines() {
                let Ok(line) = line else { return };
                match (data, line.as_str()) {
                    (true, ".") => {
                        std::thread::sleep(wait);
                        let Some(last) = last else { return };
                        w.write_all(last.as_bytes()).unwrap();
                        data = false;
                    }
                    (true, _) if cut => return,
                    (true, _) => {}
                    (false, "DATA") => {
                        data = true;
                        w.write_all(b"354 go\r\n").unwrap();
                    }
                    _ => w.write_all(b"250 ok\r\n").unwrap(),
                }
            }
        });
        port
    }

    fn give(port: u16, message: &[u8]) -> Result<()> {
        let smtp = open(&Server { endpoint: Endpoint::new("127.0.0.1", port, Security::Plain), user: "", password: "", bearer: false })?;
        // the usual wait, shortened: the last answer must not depend on it
        smtp.conn.set_read_timeout(Some(Duration::from_millis(250))).unwrap();
        deliver(smtp, "a@b.c", &["d@e.f".into()], message)
    }

    #[test]
    fn a_slow_last_answer_is_waited_for() {
        assert_eq!(give(slow(Duration::from_millis(900), Some("250 queued\r\n"), false), b"x\r\n"), Ok(()));
        assert!(progress().0 >= 3);
    }

    #[test]
    fn a_cut_after_the_last_byte_leaves_a_doubt_and_a_refusal_does_not() {
        let doubt = Err(Trouble::MaybeSent("127.0.0.1".into()));
        assert_eq!(give(slow(Duration::ZERO, None, false), b"x\r\n"), doubt);
        assert_eq!(give(slow(Duration::ZERO, Some("what?\r\n"), false), b"x\r\n"), doubt);
        assert!(!Trouble::MaybeSent(String::new()).is_network(), "nothing may send it again alone");
        assert_eq!(give(slow(Duration::ZERO, Some("552 too big\r\n"), false), b"x\r\n"), Err(Trouble::Refused("552 too big".into())));
        // cut in the middle: it has not left, and trying again is safe
        let cut = give(slow(Duration::ZERO, None, true), &b"0123456789\r\n".repeat(400_000));
        assert!(matches!(&cut, Err(why) if why.is_network()), "{cut:?}");
    }
}

/// Des serveurs d'envoi hostiles.
#[cfg(test)]
mod hostile {
    use super::*;
    use crate::fuzz;
    use std::net::TcpListener;

    fn shouts(data: Vec<u8>) -> (u16, std::sync::mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else { return };
            let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
            let _ = stream.write_all(&data);
            let _ = stream.shutdown(std::net::Shutdown::Write);
            let mut heard = Vec::new();
            let _ = stream.read_to_end(&mut heard);
            let _ = tx.send(String::from_utf8_lossy(&heard).into_owned());
        });
        (port, rx)
    }

    fn to(port: u16, security: Security) -> Server<'static> {
        Server { endpoint: Endpoint::new("127.0.0.1", port, security), user: "sam", password: "s3cret", bearer: false }
    }

    #[test]
    fn random_and_endless_answers() {
        let seed = b"220 hi
250-x
250-AUTH PLAIN LOGIN
250 8BITMIME
235 ok
250 ok
250 ok
354 go
250 done
221 bye
";
        let one = |said: Vec<u8>| {
            open_over(Conn::Said(io::Cursor::new(said)), &to(1, Security::Plain)).and_then(|smtp| {
                deliver(
                    smtp,
                    "a@b.c",
                    &["d@e.f".into()],
                    b"x
",
                )
            })
        };
        let n = fuzz::run(1.0, |rng| {
            let _ = one(rng.mangle(seed));
        });
        assert!(n > 100, "{n}");
        assert!(one(seed.to_vec()).is_ok());
        for endless in [
            b"220-x
"
            .repeat(300_000),
            b"x".repeat(3_000_000),
        ] {
            assert!(one(endless).is_err());
        }
    }

    #[test]
    fn encryption_cannot_be_turned_off() {
        // pas de chiffrement proposé, ou des réponses glissées en clair avant lui : ni mot de passe ni message
        for answer in ["502 no\r\n235 ok\r\n250 ok\r\n", "220 go\r\n250-AUTH PLAIN\r\n250 ok\r\n235 ok\r\n"] {
            let (port, rx) = shouts(format!("220 hi\r\n250-x\r\n250 AUTH PLAIN\r\n{answer}").into_bytes());
            let failed = send(&to(port, Security::StartTls), "a@b.c", &["d@e.f".into()], b"the message\r\n");
            assert!(matches!(&failed, Err(Trouble::Encryption(..))), "{failed:?}");
            let heard = rx.recv().unwrap();
            assert!(heard.ends_with("STARTTLS\r\n") && !heard.contains("AUTH") && !heard.contains("the message"), "{heard}");
        }
    }
}
