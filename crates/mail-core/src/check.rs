//! Essayer un compte avant de l'ajouter : se connecter à ses deux serveurs et s'y identifier, sans rien lire ni envoyer.

use crate::{
    imap::Imap,
    net::{Endpoint, is_this_pc},
    smtp,
    store::Account,
    trouble::Trouble,
};

/// Lequel des deux serveurs a posé problème.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Incoming,
    Outgoing,
}

/// Les empreintes retenues des serveurs de ce PC (vides pour les autres, que Windows vérifie).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Checked {
    pub imap_pin: String,
    pub smtp_pin: String,
}

/// S'identifie auprès du serveur de réception, puis auprès du serveur d'envoi. Bloque : jamais sur le fil de la fenêtre.
pub fn check(account: &Account, password: &str) -> Result<Checked, (Step, Trouble)> {
    let a = account;
    let mut out = Checked::default();
    let incoming = |e: Trouble| (Step::Incoming, e);
    let imap = Endpoint { learn: true, ..Endpoint::new(&a.imap_host, a.imap_port, a.imap_security) };
    let signed = crate::engine::sign_in(a, &imap, password).map_err(incoming)?;
    if is_this_pc(&a.imap_host) {
        out.imap_pin = signed.certificate();
    }
    Imap::logout(signed);
    let smtp = Endpoint { learn: true, ..Endpoint::new(&a.smtp_host, a.smtp_port, a.smtp_security) };
    let pin = smtp::check(&smtp::Server { endpoint: smtp, user: &a.user, password, bearer: false }).map_err(|e| (Step::Outgoing, e))?;
    if is_this_pc(&a.smtp_host) {
        out.smtp_pin = pin;
    }
    Ok(out)
}
