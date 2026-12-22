//! Les messages envoyés qui ne sont pas encore partis. Un envoi attend quelques secondes sur ce PC (`Settings::undo_send`),
//! le temps de changer d'avis, puis va au serveur. Tant que le serveur n'a pas dit oui, le message est gardé sur le
//! disque : fermer la fenêtre, une panne ou un refus ne le perdent pas.
//!
//! Sans délai (`undo_send` à 0), rien ne passe par ici : la boîte « Nouveau message » reste ouverte jusqu'à la réponse.

use super::{
    App, TIMER_LEAVE, TIMER_SEND,
    forms::{ComposeForm, KEPT, keep_form, kept_form},
    words,
};
use mail_core::{engine::Command, providers::Kind, trouble::Trouble};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

/// A closed window waits for what it has asked of the servers as long as bytes of a message still go, then at most this
/// long; and longer for the last answer to a message given whole, which a server may take its time for: ending before it
/// leaves a doubt (did it arrive?).
const LEAVE_MOST: Duration = Duration::from_secs(20);
const ANSWER_MOST: Duration = Duration::from_secs(180);

/// What closing the window does.
#[derive(Debug, PartialEq)]
pub enum Leaving {
    /// It goes.
    Now,
    /// It hides, and goes once the servers have done what was asked.
    Later,
    /// It stays: the message being written cannot be kept on this PC, and that must be known first.
    No,
}

pub struct Outgoing {
    /// Le compte qui écrit, par son nom stable : sa place peut changer entre-temps.
    pub account: String,
    pub form: ComposeForm,
    /// Encore ici : on peut l'annuler. Sinon le serveur l'a reçu de nous, et on attend sa réponse.
    pub waiting: bool,
    /// Là où il est gardé.
    dir: PathBuf,
}

/// Les dossiers où des messages en route ont été gardés, du plus ancien au plus récent.
fn kept_dirs(dir: &std::path::Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return vec![] };
    let number = |p: &PathBuf| p.file_name().and_then(|n| n.to_str()?.strip_prefix("unsent-")?.parse::<u64>().ok());
    let mut dirs: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| number(p).is_some()).collect();
    dirs.sort_by_key(number);
    dirs
}

impl App {
    /// Un message attend encore ici : on peut l'annuler.
    pub fn pending(&self) -> bool {
        self.outgoing.iter().any(|o| o.waiting)
    }

    /// Met un message en route : il part dans quelques secondes.
    pub fn queue(&mut self, mut form: ComposeForm) {
        let Some(account) = self.boxes.get(form.account).map(|mb| mb.account.id.clone()) else { return };
        // celui d'avant n'attend plus : on ne peut annuler que le dernier
        self.release();
        form.error = None;
        let last = kept_dirs(&self.store.dir).last().and_then(|p| p.file_name()?.to_str()?.strip_prefix("unsent-")?.parse::<u64>().ok()).unwrap_or(0);
        let dir = self.store.dir.join(format!("{KEPT}-{}", last + 1));
        // (not kept, on a full disk: it is still here, and the window waits for it)
        keep_form(&dir, &account, &form, form.doubt);
        self.outgoing.push(Outgoing { account, form, waiting: true, dir });
        self.toast = None;
        self.win.timer(TIMER_SEND, Some(self.set.undo_send * 1000));
        self.win.repaint();
    }

    /// Le délai est passé (ou la fenêtre se ferme) : ce qui attendait part au serveur.
    pub fn release(&mut self) {
        self.win.timer(TIMER_SEND, None);
        for o in self.outgoing.iter_mut().filter(|o| o.waiting) {
            let Some(mb) = self.boxes.iter().find(|mb| mb.account.id == o.account) else { continue };
            o.waiting = false;
            // à partir d'ici, une fermeture brutale laisserait un doute : c'est noté avec lui
            keep_form(&o.dir, &o.account, &o.form, true);
            mb.engine.send(Command::Send { draft: Box::new(o.form.to_send(&mb.account)), drop_draft: o.form.draft.clone() });
        }
        self.win.repaint();
    }

    /// « Annuler » : le dernier message envoyé revient dans sa boîte, comme il était.
    pub fn undo_send(&mut self) {
        let Some(i) = self.outgoing.iter().rposition(|o| o.waiting) else { return };
        self.win.timer(TIMER_SEND, None);
        let o = self.outgoing.remove(i);
        self.give_back(o, None);
        if self.sheet.is_some() && !self.returned.is_empty() {
            self.toast(self.s.busy_writing.to_string());
        }
        self.bring_next();
    }

    /// Un message en route revient à la personne ; il reste gardé jusqu'à ce que sa boîte s'ouvre.
    fn give_back(&mut self, o: Outgoing, error: Option<String>) {
        let mut form = o.form;
        keep_form(&o.dir, &o.account, &form, form.doubt);
        if let Some(b) = self.boxes.iter().position(|mb| mb.account.id == o.account) {
            form.account = b;
        }
        form.error = error;
        self.returned.push((form, Some(o.dir)));
    }

    /// Ouvre le prochain message revenu, dès qu'aucune boîte n'est ouverte.
    pub fn bring_next(&mut self) {
        if self.sheet.is_some() || self.menu.is_some() || self.returned.is_empty() || self.closing {
            return;
        }
        let (mut form, dir) = self.returned.remove(0);
        // il compte comme écrit : fermer sa boîte en fait un brouillon
        form.initial_rev = 0;
        form.active = 3;
        self.open_compose(form, Some((0, 0)));
        // la boîte ouverte le garde maintenant elle-même : sa place d'avant s'en va une fois que c'est fait
        self.behind = dir;
        self.keep_unsent();
    }

    /// Au lancement : les messages qui étaient en route quand Plume Mail s'est arrêté reviennent.
    pub fn bring_back_outgoing(&mut self) {
        for dir in kept_dirs(&self.store.dir) {
            let Some((form, sending)) = kept_form(&dir, |id| self.boxes.iter().position(|mb| mb.account.id == id)) else { continue };
            let mut form = ComposeForm { doubt: sending, ..form };
            form.error = self.what_is_wrong(&form);
            if !sending && self.returned.is_empty() {
                self.toast(self.s.unsent_back.to_string());
            }
            self.returned.push((form, Some(dir)));
        }
        let toast = self.toast.take();
        self.bring_next();
        self.toast = toast.or(self.toast.take());
    }

    /// Le serveur a répondu pour un message en route. Faux : ce n'était pas pour lui.
    pub fn on_sent_out(&mut self, account: &str, result: &Result<(), Trouble>) -> bool {
        // les envois d'un compte se font l'un après l'autre : la réponse est pour le plus ancien
        let Some(i) = self.outgoing.iter().position(|o| !o.waiting && o.account == account) else { return false };
        let mut o = self.outgoing.remove(i);
        o.form.doubt |= matches!(result, Err(Trouble::MaybeSent(_)));
        match result {
            Ok(()) => {
                let _ = std::fs::remove_dir_all(&o.dir);
                self.toast(self.s.sent_ok.to_string());
            }
            Err(why) => {
                let kind = self.boxes.iter().find(|mb| mb.account.id == account).map_or(Kind::Other, |mb| mb.account.kind());
                let text = words::trouble(self.s, why, kind);
                if self.sheet.is_some() {
                    self.toast(text.clone());
                }
                self.give_back(o, Some(text));
                self.bring_next();
            }
        }
        true
    }

    /// Le compte est retiré : ce qui attendait part encore, mais plus rien ne revient ici.
    pub fn forget_outgoing(&mut self, account: &str) {
        self.release();
        self.outgoing.retain(|o| {
            if o.account == account {
                let _ = std::fs::remove_dir_all(&o.dir);
            }
            o.account != account
        });
    }

    /// La fenêtre se ferme : tout de suite, ou une fois que les serveurs ont fait ce qu'on leur a demandé.
    pub fn leaving(&mut self) -> Leaving {
        if self.closing {
            // la seconde demande vient de l'application elle-même (tout est fait), ou du temps écoulé
            return Leaving::Now;
        }
        if !self.keep_unsent() && !std::mem::replace(&mut self.warned, true) {
            self.quitting = false;
            self.come_back();
            self.toast(words::lost_if_closed(self.s).to_string());
            return Leaving::No;
        }
        self.release();
        self.commit_moves(true);
        if !self.busy() {
            return Leaving::Now;
        }
        self.closing = true;
        self.moved = (mail_core::smtp::progress().0, Instant::now());
        self.win.timer(TIMER_LEAVE, Some(2000));
        Leaving::Later
    }

    /// A server has not done yet what was asked of it: a message to send, its copy, a move, a mark, a draft.
    fn busy(&self) -> bool {
        !self.outgoing.is_empty() || self.boxes.iter().any(|mb| mb.engine.owes())
    }

    /// The window waits, hidden: does it still have something to wait for?
    pub fn check_leave(&mut self) {
        if self.closing && !self.busy() {
            self.win.close();
        }
    }

    pub fn wait_to_leave(&mut self) {
        let (bytes, answer) = mail_core::smtp::progress();
        if bytes != self.moved.0 {
            self.moved = (bytes, Instant::now());
        } else if self.moved.1.elapsed() >= if answer { ANSWER_MOST } else { LEAVE_MOST } {
            // it is kept on this PC, with the doubt about it
            return self.win.close();
        }
        self.check_leave();
    }

    /// Un autre lancement rouvre la fenêtre qui se fermait : elle reste.
    pub fn stay(&mut self) {
        if std::mem::take(&mut self.closing) {
            self.win.timer(TIMER_LEAVE, None);
            self.bring_next();
        }
        (self.quitting, self.warned) = (false, false);
    }
}

#[cfg(test)]
mod tests {
    use super::{super::forms::new_rev, *};

    #[test]
    fn kept_messages_come_back_in_order() {
        let dir = std::env::temp_dir().join(format!("plume-mail-outbox-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for n in ["unsent-10", "unsent-2", "unsent", "unsent-x", "a1"] {
            std::fs::create_dir_all(dir.join(n)).unwrap();
        }
        let names: Vec<String> = kept_dirs(&dir).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["unsent-2", "unsent-10"]);
        // ce qui est gardé se relit tel quel, pièces jointes et destinataires cachés compris
        let mut form = ComposeForm::empty(1);
        form.fields = ["ann@example.com".into(), "".into(), "Plan".into(), "Bonjour".into(), "eve@example.com".into()];
        form.files = vec![("a.txt".into(), b"abc".to_vec())];
        form.draft = Some(("Drafts".into(), 7));
        let at = dir.join("unsent-3");
        keep_form(&at, "a2", &form, true);
        let find = |id: &str| (id == "a2").then_some(4);
        let (back, sending) = kept_form(&at, find).expect("kept");
        assert!(sending);
        assert_eq!((back.account, &back.fields, &back.files, &back.draft), (4, &form.fields, &form.files, &form.draft));
        // un compte qui n'est plus là : rien à rouvrir
        assert!(kept_form(&at, |_| None).is_none());
        keep_form(&at, "a2", &form, false);
        assert!(!kept_form(&at, find).unwrap().1);
        // one file replaced by another: the list has as many of them, and is another one all the same
        (form.initial, form.initial_rev) = (form.fields.clone(), form.files_rev);
        assert!(!form.changed());
        form.files = vec![("b.txt".into(), b"xyz".to_vec())];
        form.files_rev = new_rev();
        assert!(form.changed() && keep_form(&at, "a2", &form, false));
        assert_eq!(kept_form(&at, find).unwrap().0.files, form.files);
        let bins = || std::fs::read_dir(&at).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".bin")).count();
        assert_eq!(bins(), 1);
        // a file that cannot be written (its name is taken by a folder): the message kept before stays, whole
        let former = form.files.clone();
        form.files = vec![("c.txt".into(), b"123456".to_vec())];
        form.files_rev = new_rev();
        std::fs::create_dir_all(at.join(format!("{}-0.bin", form.files_rev)).join("x")).unwrap();
        assert!(!keep_form(&at, "a2", &form, false));
        assert_eq!(kept_form(&at, find).unwrap().0.files, former);
        // and if it was leaving, the doubt is noted even so
        assert!(!keep_form(&at, "a2", &form, true));
        let (back, sending) = kept_form(&at, find).unwrap();
        assert!(sending && back.files == former);
        // a file gone from the disk is told, not forgotten
        for e in std::fs::read_dir(&at).unwrap().flatten().filter(|e| e.path().is_file() && e.file_name().to_string_lossy().ends_with(".bin")) {
            std::fs::remove_file(e.path()).unwrap();
        }
        assert_eq!(kept_form(&at, find).unwrap().0.lost, ["b.txt"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
