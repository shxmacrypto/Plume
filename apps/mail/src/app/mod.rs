//! Plume Mail : la fenêtre. Les comptes et leurs dossiers à gauche, la liste des messages au milieu, le message
//! à droite. Chaque compte travaille sur son propre fil (`mail_core::engine`) ; la fenêtre lui passe des
//! commandes et reçoit ses nouvelles, sans jamais attendre le réseau.

pub mod forms;
pub mod i18n;
#[rustfmt::skip]
mod i18n_more;
mod leaving;
mod notices;
pub mod outbox;
mod picks;
pub mod settings;
mod settings_view;
mod today;
pub mod view;
pub mod words;
mod words_more;

use forms::{Confirm, Sheet};
use i18n::Strings;
use mail_core::{
    engine::{Command, Engine, News, Work},
    imap::{Folder, Role, folder_of},
    message::{self, Parsed, Summary, fold},
    providers::Kind,
    store::{Account, Contact, Store},
    trouble::Trouble,
};
use plume_ui::{
    Area, Button, Canvas, Cursor, Cx, EditStyle, Event, Handler, Hits, Mods, PaintCx, Pt, Rect, Theme, Window,
    icons::{self, Icon},
    parts::TITLE_H,
    pt, rect,
};
use settings::Settings;
use std::{any::Any, time::Instant};

/// Hauteur d'une ligne de la liste : expéditeur et date, objet, premiers mots.
pub const ROW_H: f32 = 70.0;
const TIMER_SYNC: usize = 1;
const TIMER_TOAST: usize = 2;
/// La recherche dans le texte des messages part un peu après la dernière touche.
const TIMER_SEARCH: usize = 3;
/// Le serveur a annoncé du nouveau : on relève, une fois la rafale d'annonces passée.
const TIMER_PUSH: usize = 4;
/// Un message en cours d'écriture est gardé sur ce PC de temps en temps.
pub const TIMER_KEEP: usize = 5;
/// Le message envoyé qui attend son départ s'en va ; la fenêtre fermée n'attend plus la réponse du serveur.
pub const TIMER_SEND: usize = 6;
pub const TIMER_LEAVE: usize = 7;
/// Messages taken out of a folder go to the server a little later: the time to change one's mind.
pub const TIMER_MOVE: usize = 8;
/// The accounts could not be read, or not be written: another try.
const TIMER_ACCOUNTS: usize = 9;
/// The button under the last message of a list that goes on, on the server.
pub const OLDER_H: f32 = 56.0;
/// Le courrier est relevé tout seul à cet intervalle.
const SYNC_EVERY_MS: u32 = 180_000;
/// Ce qu'un message affiche au plus : lignes, et caractères d'une ligne (une plus longue se coupe en plusieurs).
const LINES_MOST: usize = 3000;
const LINE_MOST: usize = 3000;
/// Les premiers mots d'un message dans la liste : combien de lettres, et la taille d'un message que l'on relit pour eux.
const PREVIEW_MOST: usize = 140;
const PREVIEW_SIZE: u32 = 1_000_000;

const K_BACK: u16 = 0x08;
const K_TAB: u16 = 0x09;
const K_RETURN: u16 = 0x0D;
const K_ESCAPE: u16 = 0x1B;
const K_SPACE: u16 = 0x20;
const K_PRIOR: u16 = 0x21;
const K_NEXT: u16 = 0x22;
const K_END: u16 = 0x23;
const K_HOME: u16 = 0x24;
const K_LEFT: u16 = 0x25;
const K_UP: u16 = 0x26;
const K_RIGHT: u16 = 0x27;
const K_DOWN: u16 = 0x28;
const K_DELETE: u16 = 0x2E;
const K_F5: u16 = 0x74;
const K_APPS: u16 = 0x5D;

/// Ce que la souris peut toucher.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Id {
    Min,
    Max,
    Close,
    /// Une version plus récente de la suite : ouvrir Plume Suite, qui met tout à jour.
    Update,
    New,
    Reply,
    ReplyAll,
    Forward,
    Delete,
    Unread,
    Flag,
    Archive,
    /// Déplacer le message choisi : le menu des dossiers.
    MoveTo,
    Sync,
    /// Tout ce que l'on peut faire du message choisi.
    More,
    Search,
    SearchClear,
    /// Un compte de la barre latérale ; un de ses dossiers.
    Account(usize),
    AccountMore(usize),
    Folder(usize, usize),
    AddAccount,
    /// Le même bouton dans la page (accueil, réglages) : deux commandes d'une même image n'ont jamais le même nom,
    /// sinon un lecteur d'écran prend l'une pour l'autre.
    AddAccountHere,
    /// La page des réglages, et ses commandes.
    Settings,
    AccountEdit(usize),
    AccountSign(usize),
    AccountRemove(usize),
    LangMenu,
    Toggle(&'static str),
    Choice(&'static str, usize),
    /// Les barres de défilement.
    NavBar,
    ListBar,
    ReadBar,
    PageBar,
    /// Une ligne de la liste (sa place parmi les messages affichés) ; le fond de la liste.
    Row(usize),
    /// Le nombre de messages d'une conversation : ouvrir ou fermer la conversation.
    ThreadToggle(usize),
    /// L'étoile d'une ligne : suivre le message sans l'ouvrir.
    RowFlag(usize),
    List,
    /// Under the last message: list older ones.
    Older,
    /// Le message ouvert, ses pièces jointes, ses boutons.
    Reading,
    Attachment(usize),
    Links,
    CopyText,
    EditDraft,
    /// Montrer ou cacher un texte cité.
    Quote(usize),
    /// Le menu ouvert : une de ses lignes ; le reste de la fenêtre, qui le ferme.
    Menu(usize),
    MenuDim,
    /// La boîte de dialogue : ses champs, ses boutons, son cadre, et le reste de la fenêtre assombri.
    Field(usize),
    SheetOk,
    SheetCancel,
    SheetReveal,
    /// « Se connecter avec Microsoft », à la place du mot de passe.
    SignIn,
    /// La page officielle du fournisseur ; les réglages du domaine, à chercher puis à prendre ; ajouter sans essayer.
    Page,
    LookUp,
    UseFound,
    SheetAnyway,
    /// Les serveurs du compte, remplis d'après l'adresse : les montrer pour les changer.
    Servers,
    /// L'adresse qui écrit : le menu des comptes.
    From,
    /// Ce qui ne va pas, au-dessus de la liste : ouvrir les réglages du compte.
    StatusError,
    Attach,
    SaveDraft,
    Chip(usize),
    /// Une adresse proposée sous le champ « À » ou « Cc ».
    Suggest(usize),
    SheetCard,
    SheetDim,
    /// Le mot en bas de la fenêtre ; « Annuler », tant que le message envoyé n'est pas parti.
    Toast,
    UndoSend,
    /// "Undo", for messages deleted, archived or moved a moment ago.
    UndoMove,
}

/// Ce que montre la fenêtre à droite de la barre latérale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Mail,
    Settings,
}

/// Ce que le champ de saisie ouvert édite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Editing {
    Search,
    Field(usize),
}

/// Une ligne du menu, et ce qu'elle fait.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    AddAccount,
    EditAccount(usize),
    RemoveAccount(usize),
    Signature(usize),
    Threads,
    Theme(&'static str),
    Lang(&'static str),
    OpenLink(String),
    /// Écrire à cette adresse.
    Write(String),
    /// Une commande, comme un clic sur son bouton.
    Do(Id),
    /// Lu ou non lu, suivi ou non ; supprimer ; déplacer dans un dossier (son nom pour le serveur) : ces messages.
    Mark(Vec<u32>, &'static str),
    Delete(Vec<u32>),
    Move(Vec<u32>, String),
    /// Le menu des dossiers où déplacer ces messages.
    MoveMenu(Vec<u32>),
    /// Écrire depuis ce compte.
    Sender(usize),
}

/// La langue réglée telle que le menu la connaît : un code de `plume_ui::lang::ALL`, sinon « auto » (celle de Plume
/// ou de Windows).
pub(crate) fn lang_code(setting: &str) -> &'static str {
    let code = setting.trim().to_ascii_lowercase();
    plume_ui::lang::ALL.iter().find(|l| l.1 == code).map_or("auto", |l| l.1)
}

pub struct Item {
    pub label: String,
    /// None : un trait de séparation.
    pub action: Option<Action>,
    pub icon: Option<&'static Icon>,
    /// Les touches qui font la même chose.
    pub keys: &'static str,
    pub ticked: bool,
    pub danger: bool,
}

impl Item {
    pub fn new(label: impl Into<String>, action: Action) -> Item {
        Item { label: label.into(), action: Some(action), icon: None, keys: "", ticked: false, danger: false }
    }
    fn line() -> Item {
        Item { action: None, ..Item::new("", Action::AddAccount) }
    }
    fn icon(self, icon: &'static Icon) -> Item {
        Item { icon: Some(icon), ..self }
    }
    fn keys(self, keys: &'static str) -> Item {
        Item { keys, ..self }
    }
    fn danger(self) -> Item {
        Item { danger: true, ..self }
    }
}

pub struct Menu {
    /// Le coin haut gauche du menu (il reste dans la fenêtre).
    pub at: Pt,
    pub items: Vec<Item>,
    /// La ligne choisie aux flèches.
    pub at_key: Option<usize>,
}

impl Menu {
    pub fn new(at: Pt, items: Vec<Item>) -> Menu {
        Menu { at, items, at_key: None }
    }
}

/// Un compte dans la fenêtre : ses réglages, son fil de travail, ses dossiers.
pub struct MailBox {
    pub account: Account,
    pub engine: Engine,
    pub folders: Vec<Folder>,
    pub work: Work,
    /// La dernière commande n'a pas abouti : pourquoi.
    pub error: Option<Trouble>,
    /// Ce qui distingue cette mise au travail des précédentes : les nouvelles tardives d'un fil lâché ne comptent plus.
    pub serial: u64,
    /// Les messages non lus de chaque dossier vu.
    pub unread: std::collections::HashMap<String, usize>,
    /// The highest number seen in the inbox: a message above it has just come in. None: never listed yet.
    pub top: Option<u32>,
}

/// Le message ouvert à droite.
pub struct Reading {
    pub account: usize,
    pub folder: String,
    pub uid: u32,
    /// None : il arrive (du disque ou du serveur).
    pub message: Option<Parsed>,
    /// Les adresses web que son texte contient, dans l'ordre, sans doublon.
    pub links: Vec<String>,
    /// Son texte, paragraphe par paragraphe, et la hauteur de chacun pour la largeur `laid_for`.
    pub paragraphs: Vec<String>,
    pub heights: Vec<f32>,
    pub laid_for: f32,
    pub scroll: f32,
    pub max_scroll: f32,
    /// Le message est trop long : seul son début est affiché.
    pub cut: bool,
    /// Les passages cités, repliés au départ.
    pub quotes: Vec<Quote>,
}

/// Des paragraphes cités qui se suivent (`from` compris, `to` exclu), avec la ligne qui les annonce.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quote {
    pub from: usize,
    pub to: usize,
    pub open: bool,
}

/// Ce qu'une ligne de la liste montre de sa conversation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RowInfo {
    /// Combien de messages la conversation compte (sur la ligne de tête ; 1 pour les autres).
    pub count: usize,
    /// Un message plus ancien d'une conversation ouverte, sous sa ligne de tête.
    pub child: bool,
    /// Ce qui désigne la conversation (vide : regroupement éteint).
    pub key: String,
    /// La ligne a du non-lu (pour une tête : un message de la conversation, au moins).
    pub unread: bool,
}

/// Les rectangles de la fenêtre, calculés à chaque image.
#[derive(Clone, Copy, Debug, Default)]
pub struct Lay {
    pub w: f32,
    pub h: f32,
    pub nav: Rect,
    pub list: Rect,
    pub read: Rect,
    pub search_text: Rect,
    pub list_max: f32,
    pub nav_max: f32,
}

pub struct App {
    pub win: Window,
    pub theme: Theme,
    pub s: &'static Strings,
    /// Version plus récente de la suite, si elle existe.
    pub update: Option<String>,
    pub set: Settings,
    pub store: Store,
    pub boxes: Vec<MailBox>,
    /// Le compte et le dossier affichés.
    pub cur: Option<(usize, String)>,
    pub messages: Vec<Summary>,
    /// Older messages than the listed ones, that a search found or that is being read: they are in `messages` too.
    pub extras: Vec<Summary>,
    /// How many older messages the server has beyond the listed ones; more of them were asked for.
    pub older: usize,
    pub older_asked: bool,
    /// The messages chosen together (none: one at most is chosen, `sel`), and the row where Shift starts from.
    pub picked: std::collections::BTreeSet<u32>,
    pub anchor: Option<u32>,
    /// The messages that have left the list and that the server has not taken away yet.
    pub leaves: Vec<leaving::Leave>,
    /// The notification of new mail that can still be clicked; the icon near the clock is there.
    pub notice: Option<notices::Notice>,
    pub icon: bool,
    /// Les messages affichés (leur place dans `messages`), une fois la recherche appliquée.
    pub shown: Vec<usize>,
    /// Pour chaque ligne affichée : sa conversation.
    pub rows: Vec<RowInfo>,
    /// Les conversations ouvertes dans la liste.
    pub open_threads: std::collections::HashSet<String>,
    /// Ce que la recherche dans le texte des messages a trouvé : (le texte cherché, les numéros, triés).
    pub found: Option<(String, Vec<u32>)>,
    /// Les dossiers où le serveur a annoncé du nouveau, à relever.
    pub pushed: Vec<(usize, String)>,
    /// Les personnes connues du compte qui écrit, et celles proposées sous le champ d'adresse ouvert.
    pub contacts: Vec<Contact>,
    pub suggest: Vec<Contact>,
    pub suggest_at: usize,
    pub sel: Option<u32>,
    pub list_scroll: f32,
    pub nav_scroll: f32,
    /// La page affichée ; celle des réglages défile aussi (sa hauteur, mesurée en la dessinant).
    pub page: Page,
    pub page_scroll: f32,
    pub page_h: f32,
    /// Là où est la souris, et là où le dernier menu d'un message s'est ouvert.
    pub mouse: Pt,
    pub mods: Mods,
    pub menu_at: Pt,
    /// La barre de défilement que l'on tire.
    pub drag: Option<Id>,
    /// Les premiers mots des messages déjà lus, par dossier : (la date du message, les mots).
    pub previews: std::collections::HashMap<(String, String), std::collections::HashMap<u32, (i64, String)>>,
    /// Les messages envoyés qui ne sont pas encore partis, et ceux qui reviennent (refusés, annulés) : leur boîte
    /// s'ouvre dès que la place est libre.
    pub outgoing: Vec<outbox::Outgoing>,
    pub returned: Vec<(forms::ComposeForm, Option<std::path::PathBuf>)>,
    /// The accounts to remove once they have done what was asked of them: their names, since their places can change.
    pub parting: Vec<String>,
    /// La fenêtre est fermée, mais un message n'est pas encore parti.
    pub closing: bool,
    /// How far the sends had gone when they last moved, for a window that waits for them to close.
    pub moved: (u64, Instant),
    /// Closing the window ends the program, even when it is set to keep running.
    pub quitting: bool,
    /// The message being written cannot be kept on this PC and the person was told, on closing: the next close loses it.
    pub warned: bool,
    /// The accounts file is there but cannot be read: nothing is written over it, and the window says so.
    pub no_accounts: bool,
    /// The accounts, or the message being written, could not be written on this PC: tried again (and said once).
    pub accounts_owed: bool,
    pub told_unsaved: bool,
    /// La hauteur mesurée du conseil affiché dans la boîte du compte : (son texte et sa largeur, sa hauteur).
    pub measured: Option<(String, f32, f32)>,
    pub reading: Option<Reading>,
    pub filter: String,
    pub edit: Option<Editing>,
    pub sheet: Option<Sheet>,
    pub menu: Option<Menu>,
    pub hits: Hits<Id>,
    pub hover: Option<Id>,
    pub pressed: Option<Id>,
    pub lay: Lay,
    pub toast: Option<(String, Instant)>,
    /// Pour décoder le logo de la barre de titre.
    pub wic: windows::Win32::Graphics::Imaging::IWICImagingFactory,
    pub active: bool,
    /// Les mises au travail de comptes, et les essais de comptes, jusqu'ici.
    pub serials: u64,
    pub tries: u64,
    /// Ce qui est gardé sur ce PC du message en cours d'écriture.
    pub kept: Option<forms::Mark>,
    /// Where the message being written was kept before it came back: forgotten once it is kept in its new place.
    pub behind: Option<std::path::PathBuf>,
    /// The message kept by the last session is there and could not be read: what is in its place is not erased.
    pub unread: bool,
    /// Essais automatiques : les adresses qui se seraient ouvertes dans le navigateur.
    #[cfg(feature = "test-hook")]
    pub opened: Vec<String>,
    /// Essais automatiques : les avis qui se seraient affichés.
    #[cfg(feature = "test-hook")]
    pub told: Vec<[String; 2]>,
    /// Tests: how many other starts handed over to this window.
    #[cfg(feature = "test-hook")]
    pub served: u32,
}

/// Les adresses web d'un texte, dans l'ordre, sans doublon (les vingt premières).
fn links_in(text: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for word in text.split(|c: char| c.is_whitespace() || "()<>[]\"".contains(c)) {
        let url = word.trim_end_matches(['.', ',', ';', ':', '!', '?', '\'']);
        let lower: String = url.chars().take(8).collect::<String>().to_ascii_lowercase();
        let web = (lower.starts_with("https://") || lower.starts_with("http://")) && url.len() > 10 && url.len() < 4000;
        let mail = !web && url.len() < 320 && url.contains('@') && message::addresses(url).len() == 1;
        if (web || mail) && !out.iter().any(|u| u == url) {
            out.push(url.to_string());
            if out.len() == 20 {
                break;
            }
        }
    }
    out
}

/// Le serveur où mène une adresse web, tel que le navigateur l'appellera (« xn--... » pour un nom à lettres
/// étrangères, qui peut en imiter un autre), et l'adresse récrite avec lui.
pub fn real_address(url: &str) -> Option<(String, String)> {
    let (scheme, rest) = url.split_once("://")?;
    let end = rest.find(['/', '?', '#', '\\']).unwrap_or(rest.len());
    let (authority, path) = rest.split_at(end);
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) if p.bytes().all(|b| b.is_ascii_digit()) => (h, format!(":{p}")),
        _ => (host_port, String::new()),
    };
    let ascii = if host.is_ascii() {
        host.to_ascii_lowercase()
    } else {
        let wide: Vec<u16> = host.encode_utf16().collect();
        let mut out = vec![0u16; 512];
        let n = unsafe { windows::Win32::Globalization::IdnToAscii(Default::default(), &wide, Some(&mut out)) };
        if n <= 0 {
            return None;
        }
        String::from_utf16_lossy(&out[..n as usize])
    };
    let user = authority.rsplit_once('@').map(|(u, _)| format!("{u}@")).unwrap_or_default();
    (!ascii.is_empty()).then(|| (ascii.clone(), format!("{scheme}://{user}{ascii}{port}{path}")))
}

/// Une adresse web à relire avant de l'ouvrir : elle cache son serveur derrière autre chose, ou elle est très longue.
fn needs_a_look(url: &str, host: &str) -> bool {
    let authority = url.split_once("://").map_or("", |(_, r)| r.split(['/', '?', '#', '\\']).next().unwrap_or_default());
    authority.contains('@')
        || host.contains("xn--")
        || host.split('.').all(|l| l.bytes().all(|b| b.is_ascii_digit()))
        || url.chars().count() > 90
        || url.contains('\\')
}

impl App {
    /// Ouvre une adresse web dans le navigateur. Seules les adresses web : jamais un fichier ni un programme.
    pub fn open_url(&mut self, url: String, cx: &mut Cx) {
        let lower = url.get(..8).unwrap_or_default().to_ascii_lowercase();
        if !(lower.starts_with("https://") || lower.starts_with("http://")) || url.chars().any(|c| c.is_whitespace() || c.is_control() || c == '"') {
            return;
        }
        // essais automatiques : aucun navigateur ne s'ouvre
        #[cfg(feature = "test-hook")]
        if std::env::var_os("PLUME_MAIL_PROFILE").is_some() {
            self.opened.push(url);
            return;
        }
        cx.after(move |w| {
            w.open(&url);
        });
    }

    /// Ouvre un lien d'un message : une adresse de courrier, c'est écrire ; une adresse web qui se déguise se relit d'abord.
    fn open_link(&mut self, url: &str, cx: &mut Cx) {
        let Some((host, real)) = real_address(url) else { return };
        if !needs_a_look(url, &host) {
            return self.open_url(real, cx);
        }
        let shown: String = real.chars().take(600).collect();
        self.end_edit();
        self.sheet = Some(Sheet::Confirm {
            title: self.s.link_title.into(),
            text: self.s.fill(self.s.link_text, &[&host, &shown]),
            action: self.s.link_open.into(),
            what: Confirm::OpenLink(real),
            danger: false,
        });
    }

    /// Installée, l'application regarde s'il existe une version plus récente de la suite : un bouton l'annonce
    /// dans la barre de titre, et Plume Suite met tout à jour.
    fn watch_updates(&self) {
        if !plume_update::should_check() {
            return;
        }
        let sender = self.win.sender();
        std::thread::spawn(move || {
            if let Some(v) = plume_update::newer_release() {
                sender.send(move |h, cx| {
                    if let Some(app) = h.as_any().downcast_mut::<App>() {
                        app.update = Some(v);
                        cx.repaint();
                    }
                });
            }
        });
    }

    pub fn new(win: Window, set: Settings, store: Store, wic: windows::Win32::Graphics::Imaging::IWICImagingFactory) -> App {
        let s = i18n::strings(set.language());
        let mut app = App {
            update: None,
            win,
            theme: Theme::new(set.dark(), Some(set.accent_color())),
            s,
            set,
            store,
            boxes: vec![],
            cur: None,
            messages: vec![],
            extras: vec![],
            older: 0,
            older_asked: false,
            picked: Default::default(),
            anchor: None,
            leaves: vec![],
            notice: None,
            icon: false,
            shown: vec![],
            rows: vec![],
            open_threads: Default::default(),
            found: None,
            pushed: vec![],
            contacts: vec![],
            suggest: vec![],
            suggest_at: 0,
            sel: None,
            list_scroll: 0.0,
            nav_scroll: 0.0,
            page: Page::Mail,
            page_scroll: 0.0,
            page_h: 0.0,
            mouse: Pt::default(),
            mods: Mods::default(),
            menu_at: Pt::default(),
            drag: None,
            previews: Default::default(),
            outgoing: vec![],
            returned: vec![],
            parting: vec![],
            closing: false,
            moved: (0, Instant::now()),
            quitting: false,
            warned: false,
            no_accounts: false,
            accounts_owed: false,
            told_unsaved: false,
            measured: None,
            reading: None,
            filter: String::new(),
            edit: None,
            sheet: None,
            menu: None,
            hits: Hits::default(),
            hover: None,
            pressed: None,
            lay: Lay::default(),
            toast: None,
            wic,
            active: true,
            serials: 0,
            tries: 0,
            kept: None,
            behind: None,
            unread: false,
            #[cfg(feature = "test-hook")]
            opened: vec![],
            #[cfg(feature = "test-hook")]
            told: vec![],
            #[cfg(feature = "test-hook")]
            served: 0,
        };
        app.watch_updates();
        app.start_accounts();
        app.place_icon();
        win.timer(TIMER_SYNC, Some(SYNC_EVERY_MS));
        app
    }

    /// Puts the accounts of this PC to work. A file that cannot be read now is not an empty one: it is read again later.
    fn start_accounts(&mut self) {
        let accounts = self.store.accounts();
        self.no_accounts = accounts.is_err();
        if self.no_accounts {
            return self.win.timer(TIMER_ACCOUNTS, Some(3000));
        }
        for account in accounts.unwrap_or_default() {
            self.start_box(account);
        }
        if !self.boxes.is_empty() {
            let inbox = self.inbox_of(0);
            self.open_folder(0, inbox);
            // les autres comptes aussi ont pu recevoir du courrier
            for b in 1..self.boxes.len() {
                let folder = self.inbox_of(b);
                self.boxes[b].engine.send(Command::Sync { folder });
            }
        }
    }

    /// Writes the accounts. False: they could not be; it is said, and tried again until it works.
    pub fn keep_accounts(&mut self) -> bool {
        // (accounts that could not be read are never written over)
        let done = !self.no_accounts && self.store.save_accounts(&self.boxes.iter().map(|mb| mb.account.clone()).collect::<Vec<_>>()).is_ok();
        if !done && !self.accounts_owed {
            self.toast(words::not_saved(self.s).to_string());
        }
        self.accounts_owed = !done;
        self.win.timer(TIMER_ACCOUNTS, (!done).then_some(5000));
        done
    }

    /// La fenêtre est là : les boîtes qui ont un champ de saisie peuvent s'ouvrir (il se pose sur elle).
    pub fn ready(&mut self) {
        if self.no_accounts {
            return;
        }
        match self.boxes.is_empty() {
            // premier lancement : la boîte « Ajouter un compte » s'ouvre d'elle-même
            true => self.ask_account(None),
            false => {
                self.bring_back_unsent();
                self.bring_back_outgoing();
            }
        }
    }

    /// Met un compte au travail : son fil, et ce qu'on gardait de lui sur le disque.
    pub fn start_box(&mut self, account: Account) -> usize {
        let sender = self.win.sender();
        let push = std::env::var_os("PLUME_MAIL_NO_PUSH").is_none();
        self.serials += 1;
        let serial = self.serials;
        let engine = Engine::start(account.clone(), self.store.clone(), push, move |news| {
            sender.send(move |h, cx| {
                if let Some(app) = h.as_any().downcast_mut::<App>() {
                    app.on_news(serial, news, cx);
                }
            });
        });
        let folders = self.store.folders(&account.id);
        let mut unread = std::collections::HashMap::new();
        let mut top = None;
        if let Some(inbox) = folders.iter().find(|f| f.role == Role::Inbox) {
            let listed = self.store.listing(&account.id, &inbox.raw);
            unread.insert(inbox.raw.clone(), listed.messages.iter().filter(|m| !m.flags.seen).count());
            // (a folder that was listed has the number the server gave it; before that, everything in it would seem new)
            top = (listed.uid_validity != 0).then(|| listed.messages.iter().map(|m| m.uid).max().unwrap_or(0));
        }
        // what its former thread had not done yet will not be done
        self.leaves.retain(|l| !(l.asked && l.account == account.id));
        self.boxes.push(MailBox { account, engine, folders, work: Work::Idle, error: None, serial, unread, top });
        today::publish(&self.store.dir, &self.boxes);
        self.boxes.len() - 1
    }

    /// Ce que fait un bouton sans mot, et son raccourci : dit quand la souris reste dessus, et par un lecteur d'écran.
    pub fn hint_of(&self, id: Id) -> String {
        let s = self.s;
        let flags = self.flags_of(&self.targets());
        let (text, keys) = match id {
            Id::Reply => (s.reply, "Ctrl+R"),
            Id::ReplyAll => (s.reply_all, "Ctrl+Shift+R"),
            Id::Forward => (s.forward, "Ctrl+L"),
            Id::Delete => (s.delete, "Del"),
            Id::Archive => (words::archive(s), "Ctrl+Shift+A"),
            Id::Unread => (if flags.is_some_and(|f| !f.seen) { s.mark_read } else { s.mark_unread }, "Ctrl+U"),
            Id::Flag => (if flags.is_some_and(|f| f.flagged) { s.unflag } else { s.flag }, "Ctrl+D"),
            Id::MoveTo => (words::move_to(s), "Ctrl+Shift+V"),
            _ => (s.sync, "F5"),
        };
        format!("{text} ({keys})")
    }

    /// Le nom, pour le serveur, de la boîte de réception d'un compte.
    pub fn inbox_of(&self, b: usize) -> String {
        self.boxes.get(b).and_then(|mb| mb.folders.iter().find(|f| f.role == Role::Inbox)).map_or("INBOX".to_string(), |f| f.raw.clone())
    }

    /// Le nom affiché d'un dossier : les dossiers habituels dans la langue de l'interface.
    pub fn folder_label(&self, f: &Folder) -> String {
        let s = self.s;
        match f.role {
            Role::Inbox => s.inbox,
            Role::Drafts => s.drafts,
            Role::Sent => s.sent,
            Role::Archive => s.archive,
            Role::Junk => s.junk,
            Role::Trash => s.trash,
            Role::All => s.all_mail,
            Role::Other => return f.name.clone(),
        }
        .to_string()
    }

    fn update_title(&self) {
        let title = match &self.cur {
            Some((b, raw)) => match self.boxes.get(*b) {
                Some(mb) => {
                    let folder = mb.folders.iter().find(|f| f.raw == *raw).map_or(raw.clone(), |f| self.folder_label(f));
                    format!("{folder} - {} - Plume Mail", mb.account.email)
                }
                None => "Plume Mail".into(),
            },
            None => "Plume Mail".into(),
        };
        self.win.set_title(&title);
    }

    /// Affiche un dossier : d'abord ce qu'on en gardait, puis ce que le serveur en dit.
    pub fn open_folder(&mut self, b: usize, raw: String) {
        if b >= self.boxes.len() {
            return;
        }
        self.end_edit();
        self.page = Page::Mail;
        // what was just moved must be found where it went
        self.commit_moves(true);
        let mb = &self.boxes[b];
        let listed = self.store.listing(&mb.account.id, &raw);
        (self.messages, self.older, self.older_asked) = (listed.messages, listed.older, false);
        self.extras.clear();
        self.picked.clear();
        self.anchor = None;
        mb.engine.send(Command::Sync { folder: raw.clone() });
        self.cur = Some((b, raw));
        self.filter.clear();
        self.found = None;
        self.refilter();
        self.sel = None;
        self.reading = None;
        self.list_scroll = 0.0;
        self.find_previews();
        self.update_title();
        self.win.repaint();
    }

    /// Les premiers mots des messages du dossier affiché, d'après ceux qui sont déjà gardés sur ce PC (sur un autre fil) :
    /// rien n'est demandé au serveur.
    fn find_previews(&self) {
        let Some((b, folder)) = self.cur.clone() else { return };
        let Some(account) = self.boxes.get(b).map(|mb| mb.account.id.clone()) else { return };
        let place = (account, folder);
        let known = self.previews.get(&place);
        let wanted: Vec<(u32, i64)> = self
            .messages
            .iter()
            .filter(|m| m.size <= PREVIEW_SIZE && known.and_then(|k| k.get(&m.uid)).is_none_or(|p| p.0 != m.date))
            .map(|m| (m.uid, m.date))
            .collect();
        if wanted.is_empty() {
            return;
        }
        let (store, sender) = (self.store.clone(), self.win.sender());
        std::thread::spawn(move || {
            let found: Vec<(u32, (i64, String))> = wanted
                .into_iter()
                .filter_map(|(uid, date)| Some((uid, (date, preview(&message::parse(&store.body(&place.0, &place.1, uid)?).text)))))
                .collect();
            if !found.is_empty() {
                sender.send(move |h, cx| {
                    if let Some(app) = h.as_any().downcast_mut::<App>() {
                        app.previews.entry(place).or_default().extend(found);
                        cx.repaint();
                    }
                });
            }
        });
    }

    /// Recalcule les messages affichés d'après le texte cherché (tous ses mots, dans l'objet ou les personnes, ou
    /// dans le texte des messages d'après la recherche du compte), puis les regroupe par conversation.
    pub fn refilter(&mut self) {
        if self.filter.trim().is_empty() && !self.extras.is_empty() {
            // the search is over: what it had found further down goes away, except the message being read
            let sel = self.sel;
            let (stay, go): (Vec<Summary>, Vec<Summary>) = std::mem::take(&mut self.extras).into_iter().partition(|m| sel == Some(m.uid));
            self.messages.retain(|m| !go.iter().any(|g| g.uid == m.uid));
            self.extras = stay;
        }
        self.regroup();
        self.list_scroll = 0.0;
    }

    pub fn sort_messages(&mut self) {
        self.messages.sort_by(|a, b| b.date.cmp(&a.date).then(b.uid.cmp(&a.uid)));
    }

    /// The account gave its list again: the messages found further down join it anew while the search lasts, and the one
    /// being read in any case.
    fn join_extras(&mut self) {
        let (searching, sel) = (!self.filter.trim().is_empty(), self.sel);
        let listed: std::collections::HashSet<u32> = self.messages.iter().map(|m| m.uid).collect();
        self.extras.retain(|m| !listed.contains(&m.uid) && (searching || sel == Some(m.uid)));
        if !self.extras.is_empty() {
            self.messages.extend(self.extras.iter().cloned());
            self.sort_messages();
        }
    }

    /// Counts again the unread messages of the folder shown, without those that are leaving it.
    pub fn count_unread(&mut self) {
        let Some((b, folder)) = self.cur.clone() else { return };
        let Some(id) = self.boxes.get(b).map(|mb| mb.account.id.clone()) else { return };
        let gone = self.leaving_from(&id, &folder);
        let n = self.messages.iter().filter(|m| !m.flags.seen && !gone.contains(&m.uid)).count();
        self.boxes[b].unread.insert(folder, n);
        today::publish(&self.store.dir, &self.boxes);
        if self.icon {
            self.place_icon();
        }
    }

    /// Comme `refilter`, sans bouger la liste.
    pub fn regroup(&mut self) {
        let place = self.cur.as_ref().and_then(|(b, folder)| Some((self.boxes.get(*b)?.account.id.clone(), folder.clone())));
        let gone = place.map(|(id, folder)| self.leaving_from(&id, &folder)).unwrap_or_default();
        self.picked.retain(|uid| !gone.contains(uid) && self.messages.iter().any(|m| m.uid == *uid));
        let needle = fold(self.filter.trim());
        let words: Vec<&str> = needle.split_whitespace().collect();
        let found: Option<&Vec<u32>> = self.found.as_ref().filter(|(text, _)| fold(text.trim()) == needle).map(|(_, uids)| uids);
        let matches: Vec<usize> = (0..self.messages.len())
            .filter(|&i| {
                let m = &self.messages[i];
                !gone.contains(&m.uid)
                    && (words.is_empty() || {
                        let hay = fold(&format!("{} {} {} {}", m.subject, m.from_name, m.from, m.to));
                        words.iter().all(|w| hay.contains(w)) || found.is_some_and(|f| f.binary_search(&m.uid).is_ok())
                    })
            })
            .collect();
        self.shown.clear();
        self.rows.clear();
        if !self.set.threads {
            for i in matches {
                self.shown.push(i);
                self.rows.push(RowInfo { count: 1, child: false, key: String::new(), unread: !self.messages[i].flags.seen });
            }
            return;
        }
        // la liste va du plus récent au plus ancien : la première ligne d'une conversation est son dernier message
        let thread = message::threads(&self.messages);
        let mut members: std::collections::HashMap<usize, Vec<usize>> = std::collections::HashMap::new();
        for &i in &matches {
            members.entry(thread[i]).or_default().push(i);
        }
        let mut done = std::collections::HashSet::new();
        for &i in &matches {
            if !done.insert(thread[i]) {
                continue;
            }
            let group = &members[&thread[i]];
            // la conversation se reconnaît à son premier message, qui ne change pas quand une réponse arrive
            let first = &self.messages[*group.last().unwrap_or(&i)];
            let key = if first.message_id.is_empty() { format!("uid:{}", first.uid) } else { first.message_id.clone() };
            let open = group.len() > 1 && self.open_threads.contains(&key);
            let unread = group.iter().any(|&j| !self.messages[j].flags.seen);
            self.shown.push(group[0]);
            self.rows.push(RowInfo { count: group.len(), child: false, key: key.clone(), unread });
            if open {
                for &j in &group[1..] {
                    self.shown.push(j);
                    self.rows.push(RowInfo { count: 1, child: true, key: key.clone(), unread: !self.messages[j].flags.seen });
                }
            }
        }
    }

    /// Ouvre ou ferme une conversation de la liste (`open` : None pour basculer).
    pub fn fold_thread(&mut self, row: usize, open: Option<bool>) {
        let Some(info) = self.rows.get(row) else { return };
        let key = info.key.clone();
        let whole = self.rows.iter().filter(|r| r.key == key).map(|r| if r.child { 1 } else { r.count }).max().unwrap_or(1);
        if key.is_empty() || whole < 2 {
            return;
        }
        let now = self.open_threads.contains(&key);
        match open.unwrap_or(!now) {
            true => self.open_threads.insert(key),
            false => self.open_threads.remove(&key),
        };
        self.regroup();
        self.win.repaint();
    }

    /// La recherche dans le texte des messages, auprès du compte (ce qui est gardé ici, puis le serveur).
    fn search_text(&mut self) {
        let text = self.filter.trim().to_string();
        if text.is_empty() {
            return;
        }
        if let Some((b, folder)) = self.cur.clone() {
            self.boxes[b].engine.send(Command::Search { folder, text });
        }
    }

    /// Le message sélectionné, dans la liste.
    pub fn selected(&self) -> Option<&Summary> {
        let uid = self.sel?;
        self.messages.iter().find(|m| m.uid == uid)
    }

    /// Sélectionne la ligne `row` de la liste affichée et ouvre son message.
    pub fn select(&mut self, row: usize) {
        let (Some(&i), Some((b, folder))) = (self.shown.get(row), self.cur.clone()) else { return };
        let uid = self.messages[i].uid;
        self.sel = Some(uid);
        self.anchor = Some(uid);
        self.picked.clear();
        // la tête d'une conversation fermée : elle s'ouvre, ses messages plus anciens apparaissent dessous
        if self.rows.get(row).is_some_and(|r| !r.child && r.count > 1) {
            self.fold_thread(row, Some(true));
        }
        self.reading = Some(Reading {
            account: b,
            folder: folder.clone(),
            uid,
            message: None,
            links: vec![],
            paragraphs: vec![],
            heights: vec![],
            laid_for: 0.0,
            scroll: 0.0,
            max_scroll: 0.0,
            cut: false,
            quotes: vec![],
        });
        self.boxes[b].engine.send(Command::Read { folder, uid });
        let row = self.shown.iter().position(|&k| self.messages[k].uid == uid).unwrap_or(row);
        self.reveal(row);
        self.win.repaint();
    }

    /// Fait défiler la liste pour que la ligne `row` soit visible.
    pub fn reveal(&mut self, row: usize) {
        let (top, view) = (row as f32 * ROW_H, self.lay.list.h);
        if top < self.list_scroll {
            self.list_scroll = top;
        } else if view > 0.0 && top + ROW_H > self.list_scroll + view {
            self.list_scroll = top + ROW_H - view;
        }
    }

    pub fn toast(&mut self, text: String) {
        self.toast = Some((text, Instant::now()));
        self.win.timer(TIMER_TOAST, Some(4500));
        self.win.repaint();
    }

    // ───────────────────────── les nouvelles des comptes ─────────────────────────

    pub fn on_news(&mut self, serial: u64, news: News, cx: &mut Cx) {
        // les nouvelles d'un fil lâché (compte retiré, ou reparti avec d'autres réglages) ne comptent plus
        let find = |boxes: &[MailBox], id: &str| boxes.iter().position(|mb| mb.account.id == id && mb.serial == serial);
        match news {
            News::Folders { account, folders } => {
                if let Some(b) = find(&self.boxes, &account) {
                    self.boxes[b].folders = folders;
                    self.update_title();
                }
            }
            News::Messages { account, folder, messages, older } => {
                let Some(b) = find(&self.boxes, &account) else { return };
                self.boxes[b].error = None;
                let gone = self.leaving_from(&account, &folder);
                self.boxes[b].unread.insert(folder.clone(), messages.iter().filter(|m| !m.flags.seen && !gone.contains(&m.uid)).count());
                today::publish(&self.store.dir, &self.boxes);
                if self.icon {
                    self.place_icon();
                }
                self.look_for_new(b, &folder, &messages);
                if self.cur.as_ref().is_some_and(|(cb, cf)| *cb == b && *cf == folder) {
                    (self.messages, self.older, self.older_asked) = (messages, older, false);
                    self.join_extras();
                    self.regroup();
                    self.find_previews();
                    // le message ouvert a quitté le dossier (supprimé, déplacé) : plus rien à droite
                    if self.sel.is_some_and(|uid| !self.messages.iter().any(|m| m.uid == uid)) {
                        self.sel = None;
                        self.reading = None;
                    }
                }
            }
            News::Left { account, folder, uids } => {
                if find(&self.boxes, &account).is_some() {
                    self.left(&account, &folder, &uids);
                }
            }
            News::NoCopy { account, why } => {
                let kind = find(&self.boxes, &account).map_or(Kind::Other, |b| self.boxes[b].account.kind());
                self.toast(format!("{} {}", words::no_copy(self.s), words::trouble(self.s, &why, kind)));
            }
            News::Message { account, folder, uid, message } => {
                let Some(b) = find(&self.boxes, &account) else { return };
                // (one found beyond the list: only the window knows its line)
                if self.cur.as_ref().is_some_and(|(cb, cf)| *cb == b && *cf == folder) {
                    self.extras.iter_mut().chain(self.messages.iter_mut()).filter(|m| m.uid == uid).for_each(|m| m.flags.seen = true);
                    self.regroup();
                }
                let known = self.previews.entry((account, folder.clone())).or_default();
                known.insert(uid, (message.summary.date, preview(&message.text)));
                if let Some(r) = self.reading.as_mut().filter(|r| r.account == b && r.folder == folder && r.uid == uid) {
                    (r.paragraphs, r.cut) = paragraphs(&message.text);
                    r.cut |= message.cut;
                    r.quotes = quotes(&r.paragraphs);
                    r.links = links_in(&message.text);
                    r.message = Some(*message);
                    r.laid_for = 0.0;
                    r.scroll = 0.0;
                }
            }
            News::Sent { account, result } => {
                // (d'abord les messages en route : leur compte a pu repartir entre-temps avec d'autres réglages)
                if self.on_sent_out(&account, &result) {
                } else if let Some(b) = find(&self.boxes, &account) {
                    self.on_sent(b, result);
                }
            }
            News::DraftSaved { account, result } => {
                if let Some(b) = find(&self.boxes, &account) {
                    if let Ok((folder, _)) = &result
                        && self.cur.as_ref().is_some_and(|(cb, cf)| *cb == b && cf == folder)
                    {
                        self.boxes[b].engine.send(Command::Sync { folder: folder.clone() });
                    }
                    self.on_draft_saved(b, result);
                }
            }
            News::Found { account, folder, text, uids, extra } => {
                let Some(b) = find(&self.boxes, &account) else { return };
                if !self.cur.as_ref().is_some_and(|(cb, cf)| *cb == b && *cf == folder) {
                    return;
                }
                // trouvés plus loin que les messages gardés : ils rejoignent la liste le temps de la recherche
                for m in extra {
                    if !self.messages.iter().any(|k| k.uid == m.uid) {
                        self.messages.push(m.clone());
                        self.extras.push(m);
                    }
                }
                self.sort_messages();
                self.found = Some((text, uids));
                self.regroup();
            }
            News::Changed { account, folder } => {
                if let Some(b) = find(&self.boxes, &account) {
                    if !self.pushed.contains(&(b, folder.clone())) {
                        self.pushed.push((b, folder));
                    }
                    cx.timer(TIMER_PUSH, Some(400));
                }
            }
            News::Working { account, work } => {
                if let Some(b) = find(&self.boxes, &account) {
                    self.boxes[b].work = work;
                }
            }
            News::Failed { account, why, stayed } => {
                if let Some(b) = find(&self.boxes, &account) {
                    self.older_asked = false;
                    if let Some((folder, uids)) = stayed {
                        self.stayed(&account, &folder, &uids);
                    }
                    let text = words::trouble(self.s, &why, self.boxes[b].account.kind());
                    // la même panne à chaque relève se dit une fois
                    // (celle du compte affiché s'y lit en entier, au-dessus de ses messages : rien de plus à dire)
                    let again = self.boxes[b].error.as_ref() == Some(&why);
                    self.boxes[b].error = Some(why);
                    let shown = self.page == Page::Mail && self.cur.as_ref().is_some_and(|c| c.0 == b);
                    if !again && !shown {
                        self.toast(text);
                    }
                }
            }
        }
        self.part_ways(false);
        self.check_leave();
        cx.repaint();
    }

    // ───────────────────────── ce que l'on fait des messages ─────────────────────────

    /// Relève le courrier : le dossier affiché et la boîte de réception de chaque compte. `asked` : la personne le
    /// demande ; tout seul, un compte dont le mot de passe est refusé n'insiste pas (son serveur le bloquerait).
    pub fn sync(&mut self, asked: bool) {
        for b in 0..self.boxes.len() {
            if !asked && self.boxes[b].error.as_ref().is_some_and(Trouble::needs_the_person) {
                continue;
            }
            let inbox = self.inbox_of(b);
            if let Some((cb, folder)) = self.cur.clone()
                && cb == b
                && folder != inbox
            {
                self.boxes[b].engine.send(Command::Sync { folder });
            }
            self.boxes[b].engine.send(Command::Sync { folder: inbox });
        }
    }

    /// Lu ou non lu (`\\Seen`), suivi ou non (`\\Flagged`) : ces messages de la liste. Several that differ are first made
    /// alike: read, or followed.
    fn toggle(&mut self, uids: Vec<u32>, flag: &'static str) {
        let (Some((b, folder)), Some(flags)) = (self.cur.clone(), self.flags_of(&uids)) else { return };
        let on = if flag == "\\Seen" { !flags.seen } else { !flags.flagged };
        // shown at once; the server hears of it, and its next list has the last word
        for m in self.messages.iter_mut().chain(self.extras.iter_mut()).filter(|m| uids.contains(&m.uid)) {
            if flag == "\\Seen" {
                m.flags.seen = on;
            } else {
                m.flags.flagged = on;
            }
        }
        self.regroup();
        self.count_unread();
        self.boxes[b].engine.send(Command::Flag { folder, uids, flag, on });
    }

    /// Le dossier d'archives du compte affiché (chez Gmail, « Tous les messages »), quand il y en a un et qu'on n'y est pas.
    pub fn archive_of(&self) -> Option<String> {
        let (b, folder) = self.cur.as_ref()?;
        let folders = &self.boxes.get(*b)?.folders;
        let raw = [Role::Archive, Role::All].iter().find_map(|r| folder_of(folders, *r).filter(|f| !f.no_select))?.raw.clone();
        (raw != *folder).then_some(raw)
    }

    fn archive(&mut self, uids: Vec<u32>) {
        if let Some(to) = self.archive_of() {
            self.take_out(uids, Some(to));
        }
    }

    /// Supprime ces messages : à la corbeille ; s'ils y sont déjà (ou s'il n'y en a pas), pour de bon, après confirmation.
    fn delete(&mut self, uids: Vec<u32>) {
        let Some((b, folder)) = self.cur.clone().filter(|_| !uids.is_empty()) else { return };
        let trash = folder_of(&self.boxes[b].folders, Role::Trash).map(|f| f.raw.clone());
        match trash {
            Some(trash) if trash != folder => self.take_out(uids, Some(trash)),
            _ => {
                self.end_edit();
                let text = match uids.len() {
                    1 => self.s.delete_text.to_string(),
                    n => format!("{}  ·  {}", self.s.count(n, self.s.message), words::delete_many(self.s)),
                };
                self.sheet = Some(Sheet::Confirm {
                    title: self.s.delete_title.into(),
                    text,
                    action: self.s.delete.into(),
                    what: Confirm::DeleteMessages { account: b, folder, uids },
                    danger: true,
                });
            }
        }
        self.win.repaint();
    }

    /// Les adresses web du message ouvert.
    pub fn links(&self) -> &[String] {
        self.reading.as_ref().map_or(&[], |r| r.links.as_slice())
    }

    // ───────────────────────── champs de saisie ─────────────────────────

    pub fn edit_style(&self, placeholder: &str, password: bool, multiline: bool) -> EditStyle {
        EditStyle {
            fg: self.theme.t1,
            bg: self.theme.fill.over(forms::sheet_color(&self.theme)),
            size: 13.0,
            select: None,
            placeholder: placeholder.to_string(),
            password,
            multiline,
        }
    }

    pub fn start_search(&mut self) {
        if self.sheet.is_some() || self.cur.is_none() {
            return;
        }
        self.page = Page::Mail;
        self.edit = Some(Editing::Search);
        let style = EditStyle { bg: self.theme.fill.over(self.theme.bg), ..self.edit_style(self.s.search, false, false) };
        self.win.edit_show(self.lay.search_text, &self.filter, &style);
        self.win.repaint();
    }

    /// Ferme le champ de saisie ouvert (ce qui y était tapé est déjà pris en compte).
    pub fn end_edit(&mut self) {
        if self.edit.take().is_some() {
            self.win.edit_hide();
            self.win.repaint();
        }
    }

    // ───────────────────────── souris et clavier ─────────────────────────

    fn click(&mut self, id: Id, cx: &mut Cx) {
        match id {
            Id::Update => {
                plume_update::open_suite_update();
            }
            Id::Min => cx.after(|w| w.minimize()),
            Id::Max => cx.after(|w| w.toggle_maximize()),
            Id::Close => cx.after(|w| w.close()),
            Id::New => self.compose(forms::Start::New),
            Id::Reply => self.compose(forms::Start::Reply { all: false }),
            Id::ReplyAll => self.compose(forms::Start::Reply { all: true }),
            Id::Forward => self.compose(forms::Start::Forward),
            Id::Delete | Id::Unread | Id::Flag | Id::Archive => {
                let uids = self.targets();
                match id {
                    Id::Delete => self.delete(uids),
                    Id::Archive => self.archive(uids),
                    Id::Unread => self.toggle(uids, "\\Seen"),
                    _ => self.toggle(uids, "\\Flagged"),
                }
            }
            Id::MoveTo => self.move_menu(self.targets(), self.under(Id::MoveTo)),
            Id::Sync => self.sync(true),
            Id::More => {
                let at = self.under(Id::More);
                self.message_menu(self.targets(), at);
            }
            Id::Search => self.start_search(),
            Id::SearchClear => {
                self.end_edit();
                self.filter.clear();
                self.refilter();
            }
            Id::Account(b) => {
                let inbox = self.inbox_of(b);
                self.open_folder(b, inbox);
            }
            Id::Folder(b, f) => {
                if let Some(folder) = self.boxes.get(b).and_then(|mb| mb.folders.get(f)).filter(|f| !f.no_select) {
                    let raw = folder.raw.clone();
                    self.open_folder(b, raw);
                }
            }
            Id::AccountMore(b) => {
                let items = self.account_items(b);
                self.end_edit();
                self.menu = Some(Menu::new(self.under(Id::AccountMore(b)), items));
            }
            Id::AddAccount | Id::AddAccountHere => self.ask_account(None),
            Id::Settings => {
                self.end_edit();
                self.page = if self.page == Page::Settings { Page::Mail } else { Page::Settings };
                self.page_scroll = 0.0;
            }
            Id::AccountEdit(_) | Id::AccountSign(_) | Id::AccountRemove(_) | Id::LangMenu | Id::Toggle(_) | Id::Choice(..) => self.settings_click(id, cx),
            Id::Row(row) if self.mods.ctrl => self.pick(row),
            Id::Row(row) if self.mods.shift => self.pick_to(row),
            Id::Row(row) => self.select(row),
            Id::Older => self.ask_older(),
            Id::RowFlag(row) => {
                if let Some(uid) = self.shown.get(row).map(|&i| self.messages[i].uid) {
                    self.toggle(vec![uid], "\\Flagged");
                }
            }
            Id::Quote(q) => {
                if let Some(q) = self.reading.as_mut().and_then(|r| r.quotes.get_mut(q)) {
                    q.open = !q.open;
                }
            }
            Id::ThreadToggle(row) => self.fold_thread(row, None),
            Id::EditDraft => self.edit_draft(),
            Id::Attachment(i) => self.ask_attachment(i, cx),
            Id::Links => self.links_menu(),
            Id::CopyText => {
                if let Some(text) = self.reading.as_ref().and_then(|r| r.message.as_ref()).map(|m| m.text.clone()) {
                    let done = self.win.copy_text(&text);
                    self.toast(if done { self.s.copied } else { words::not_copied(self.s) }.to_string());
                }
            }
            Id::Menu(i) => {
                if let Some(action) = self.menu.take().and_then(|m| m.items.into_iter().nth(i)).and_then(|i| i.action) {
                    self.act(action, cx);
                }
            }
            Id::MenuDim => self.close_menu(),
            Id::Field(_) | Id::SheetOk | Id::SheetCancel | Id::SheetReveal | Id::SignIn | Id::Attach | Id::SaveDraft | Id::Chip(_) | Id::Suggest(_) => {
                self.sheet_click(id, cx)
            }
            Id::Page | Id::LookUp | Id::UseFound | Id::SheetAnyway | Id::From | Id::Servers => self.sheet_click(id, cx),
            Id::UndoSend => self.undo_send(),
            Id::UndoMove => self.take_back(),
            Id::StatusError => {
                if let Some(b) = self.shown_account() {
                    let why = self.boxes[b].error.clone();
                    self.ask_account(Some(b));
                    if let (Some(why), Some(Sheet::Account(f))) = (why, self.sheet.as_mut()) {
                        f.error = Some(words::trouble(self.s, &why, self.boxes[b].account.kind()));
                        self.place_edit();
                    }
                }
            }
            // (seen: what could still be undone goes on its way)
            Id::Toast => {
                self.toast = None;
                self.commit_moves(true);
            }
            Id::List | Id::Reading | Id::SheetCard | Id::SheetDim | Id::NavBar | Id::ListBar | Id::ReadBar | Id::PageBar => {}
        }
        cx.repaint();
    }

    fn act(&mut self, action: Action, cx: &mut Cx) {
        match action {
            Action::AddAccount => self.ask_account(None),
            Action::EditAccount(b) => self.ask_account(Some(b)),
            Action::RemoveAccount(b) => {
                if let Some(email) = self.boxes.get(b).map(|mb| mb.account.email.clone()) {
                    self.end_edit();
                    self.sheet = Some(Sheet::Confirm {
                        title: self.s.remove_title.into(),
                        text: format!("{email} — {}", self.s.remove_text),
                        action: self.s.remove.into(),
                        what: Confirm::RemoveAccount(b),
                        danger: true,
                    });
                }
            }
            Action::Signature(b) => self.ask_signature(b),
            Action::Threads => {
                self.set.threads = !self.set.threads;
                self.set.save();
                self.regroup();
            }
            Action::Theme(theme) => {
                self.set.theme = theme.to_string();
                self.set.own_theme = true;
                self.set.save();
                self.theme = Theme::new(self.set.dark(), Some(self.set.accent_color()));
            }
            Action::Lang(lang) => {
                self.set.lang = lang.to_string();
                self.set.own_lang = true;
                self.set.save();
                self.s = i18n::strings(self.set.language());
                self.update_title();
            }
            Action::OpenLink(url) => self.open_link(&url, cx),
            Action::Write(address) => self.compose_to(&format!("mailto:{address}")),
            Action::Do(id) => self.click(id, cx),
            Action::Mark(uids, flag) => self.toggle(uids, flag),
            Action::Delete(uids) => self.delete(uids),
            Action::Move(uids, to) => self.take_out(uids, Some(to)),
            Action::MoveMenu(uids) => {
                // à la place du menu qui l'a demandé
                let at = self.menu_at;
                self.move_menu(uids, at);
            }
            Action::Sender(b) => self.set_sender(b),
        }
    }

    /// Ferme le menu ; dans la boîte « Nouveau message », on se remet à écrire.
    fn close_menu(&mut self) {
        self.menu = None;
        if let Some(Sheet::Compose(f)) = self.sheet.as_ref()
            && !f.sending
            && !f.saving
        {
            let active = f.active;
            self.open_field(active, None);
        }
    }

    /// Juste sous un bouton : là où son menu s'ouvre.
    pub fn under(&self, id: Id) -> Pt {
        self.hits.rect_of(|h| *h == id).map_or(self.mouse, |r| pt(r.x, r.bottom() + 6.0))
    }

    /// Ce que l'on peut faire de ces messages : celui qui est ouvert se transmet aussi ; un autre se range sans l'ouvrir.
    fn message_menu(&mut self, uids: Vec<u32>, at: Pt) {
        let s = self.s;
        let Some(flags) = self.flags_of(&uids) else { return };
        let mut items = vec![];
        if self.reading.as_ref().is_some_and(|r| uids[..] == [r.uid] && r.message.is_some()) {
            items.extend([
                Item::new(s.reply, Action::Do(Id::Reply)).icon(&icons::REPLY).keys("Ctrl+R"),
                Item::new(s.reply_all, Action::Do(Id::ReplyAll)).icon(&icons::REPLY_ALL).keys("Ctrl+Shift+R"),
                Item::new(s.forward, Action::Do(Id::Forward)).icon(&icons::MAIL_FORWARD).keys("Ctrl+L"),
                Item::line(),
            ]);
        }
        items.push(Item::new(if flags.seen { s.mark_unread } else { s.mark_read }, Action::Mark(uids.clone(), "\\Seen")).icon(&icons::MAIL).keys("Ctrl+U"));
        items.push(Item::new(if flags.flagged { s.unflag } else { s.flag }, Action::Mark(uids.clone(), "\\Flagged")).icon(&icons::STAR).keys("Ctrl+D"));
        items.push(Item::line());
        if let Some(to) = self.archive_of() {
            items.push(Item::new(words::archive(s), Action::Move(uids.clone(), to)).icon(&icons::ARCHIVE).keys("Ctrl+Shift+A"));
        }
        items.push(Item::new(words::move_to(s), Action::MoveMenu(uids.clone())).icon(&view::MOVE).keys("Ctrl+Shift+V"));
        items.push(Item::new(s.delete, Action::Delete(uids)).icon(&icons::TRASH).keys("Del").danger());
        self.end_edit();
        self.menu_at = at;
        self.menu = Some(Menu::new(at, items));
    }

    /// List older messages: `mail_core::engine::LIMIT` more of them.
    fn ask_older(&mut self) {
        if let Some((b, folder)) = self.cur.clone().filter(|_| !self.older_asked) {
            self.older_asked = true;
            self.boxes[b].engine.send(Command::Older { folder });
        }
    }

    /// Les dossiers du compte où déplacer des messages (tous, sauf celui où ils sont).
    fn move_menu(&mut self, uids: Vec<u32>, at: Pt) {
        let Some((b, folder)) = self.cur.clone().filter(|_| !uids.is_empty()) else { return };
        let items: Vec<Item> = self.boxes[b]
            .folders
            .iter()
            .filter(|f| !f.no_select && f.raw != folder)
            .map(|f| Item::new(self.folder_label(f), Action::Move(uids.clone(), f.raw.clone())).icon(view::folder_icon(f.role)))
            .collect();
        self.end_edit();
        self.menu = (!items.is_empty()).then(|| Menu::new(at, items));
    }

    /// Ce que l'on peut faire d'un compte.
    fn account_items(&self, b: usize) -> Vec<Item> {
        let s = self.s;
        let Some(mb) = self.boxes.get(b) else { return vec![] };
        let email = &mb.account.email;
        vec![
            Item::new(s.fill(s.edit_account, &[email]), Action::EditAccount(b)).icon(&icons::GEAR),
            Item::new(s.fill(s.signature_menu, &[email]), Action::Signature(b)).icon(&icons::PENCIL),
            Item::new(s.fill(s.remove_account, &[email]), Action::RemoveAccount(b)).icon(&icons::TRASH).danger(),
        ]
    }

    /// Le menu des liens du message ouvert : le vrai serveur de chacun d'abord, puis l'adresse entière.
    fn links_menu(&mut self) {
        let s = self.s;
        let items: Vec<Item> = self
            .links()
            .iter()
            .filter_map(|link| {
                if !link.contains("://") {
                    return Some(Item::new(s.fill(s.write_to, &[link]), Action::Write(link.clone())).icon(&icons::MAIL));
                }
                let (host, real) = real_address(link)?;
                Some(Item::new(format!("{host}  —  {real}"), Action::OpenLink(link.clone())).icon(&view::LINK))
            })
            .collect();
        if !items.is_empty() {
            self.menu = Some(Menu::new(self.under(Id::Links), items));
        }
    }

    /// Enregistre une pièce jointe du message ouvert, là où l'utilisateur le demande.
    pub fn save_attachment(&mut self, index: usize, cx: &mut Cx) {
        let Some(r) = self.reading.as_ref() else { return };
        // le nom est déjà sans dossier, sans caractère interdit ni nom réservé (message::file_name)
        let Some(name) = r.message.as_ref().and_then(|m| m.attachments.get(index)).map(|a| a.name.clone()) else { return };
        let Some(raw) = self.boxes.get(r.account).and_then(|mb| self.store.body(&mb.account.id, &r.folder, r.uid)) else {
            // (the message could not be kept on this PC: a full disk)
            return self.toast(self.s.save_failed.to_string());
        };
        let Some(data) = message::attachment(&raw, index) else { return };
        let (s, hwnd) = (self.s, self.win.hwnd);
        let ext = name.rsplit_once('.').map(|(_, e)| e.to_string()).unwrap_or_default();
        cx.after(move |win| {
            let Some(path) = plume_ui::dialogs::save_as(hwnd, s.save_title, &name, &ext, &[(s.all_files, "*.*")]) else { return };
            let text = match std::fs::write(&path, &data) {
                Ok(()) => {
                    // Windows sait ainsi que le fichier vient d'ailleurs : il prévient avant de l'exécuter
                    let mut mark = path.clone().into_os_string();
                    mark.push(":Zone.Identifier");
                    let _ = std::fs::write(mark, "[ZoneTransfer]\r\nZoneId=3\r\n");
                    s.fill(s.saved_to, &[&path.display().to_string()])
                }
                Err(_) => s.save_failed.to_string(),
            };
            win.with(|h, _| {
                if let Some(app) = h.as_any().downcast_mut::<App>() {
                    app.toast(text);
                }
            });
        });
    }

    /// Enregistrer une pièce jointe ; une qui peut lancer un programme se dit d'abord.
    fn ask_attachment(&mut self, index: usize, cx: &mut Cx) {
        let Some(name) = self.reading.as_ref().and_then(|r| r.message.as_ref()).and_then(|m| m.attachments.get(index)).map(|a| a.name.clone()) else {
            return;
        };
        if !message::can_run(&name) {
            return self.save_attachment(index, cx);
        }
        self.end_edit();
        self.sheet = Some(Sheet::Confirm {
            title: self.s.run_title.into(),
            text: self.s.fill(self.s.run_text, &[&name]),
            action: self.s.run_save.into(),
            what: Confirm::SaveAttachment(index),
            danger: true,
        });
    }

    fn hit(&self, p: Pt) -> Option<Id> {
        self.hits.at(p).copied()
    }

    fn mouse_down(&mut self, p: Pt, button: Button, mods: Mods, cx: &mut Cx) {
        let id = self.hit(p);
        (self.mouse, self.mods) = (p, mods);
        if button == Button::Right && self.menu.is_none() && self.sheet.is_none() {
            // le menu de ce qui est sous la souris : un message (sans l'ouvrir), un compte
            match id {
                Some(Id::Row(row) | Id::RowFlag(row) | Id::ThreadToggle(row)) => {
                    if let Some(uid) = self.shown.get(row).map(|&i| self.messages[i].uid) {
                        // one of the chosen ones: the menu is for them all
                        let uids = if self.picked.contains(&uid) { self.targets() } else { vec![uid] };
                        self.message_menu(uids, p);
                    }
                }
                Some(Id::Account(b) | Id::AccountMore(b)) => {
                    self.end_edit();
                    self.menu = Some(Menu::new(p, self.account_items(b)));
                }
                _ => {}
            }
            return cx.repaint();
        }
        if button != Button::Left {
            return;
        }
        // un clic hors d'un champ de recherche ouvert le referme ; dans une boîte de dialogue, le champ reste
        if self.edit == Some(Editing::Search) && id != Some(Id::Search) {
            self.end_edit();
        }
        self.pressed = id;
        if let Some(bar @ (Id::NavBar | Id::ListBar | Id::ReadBar | Id::PageBar)) = id {
            self.drag = Some(bar);
            cx.capture(true);
            self.pull(p.y);
        }
        cx.repaint();
    }

    /// La barre de défilement tirée suit la souris : son milieu vient à la hauteur `y`.
    fn pull(&mut self, y: f32) {
        let share = |area: Rect, max: f32| {
            let thumb = (area.h * area.h / (area.h + max).max(1.0)).max(36.0);
            ((y - area.y - thumb / 2.0) / (area.h - thumb).max(1.0)).clamp(0.0, 1.0) * max
        };
        match self.drag {
            Some(Id::NavBar) => self.nav_scroll = share(self.lay.nav, self.lay.nav_max),
            Some(Id::ListBar) => self.list_scroll = share(self.lay.list, self.lay.list_max),
            Some(Id::PageBar) => self.page_scroll = share(self.lay.read, (self.page_h - self.lay.read.h).max(0.0)),
            Some(Id::ReadBar) => {
                let area = self.lay.read;
                if let Some(r) = self.reading.as_mut() {
                    r.scroll = share(area, r.max_scroll);
                }
            }
            _ => {}
        }
        self.win.repaint();
    }

    fn mouse_up(&mut self, p: Pt, button: Button, cx: &mut Cx) {
        if button != Button::Left {
            return;
        }
        let pressed = self.pressed.take();
        // (a click counts with the keys held when it began, and only it)
        let mods = self.mods;
        if self.drag.take().is_some() {
            cx.capture(false);
            return cx.repaint();
        }
        let id = self.hit(p);
        if let Some(id) = id.filter(|id| Some(*id) == pressed) {
            self.mods = mods;
            self.click(id, cx);
        }
        self.mods = Mods::default();
        cx.repaint();
    }

    fn wheel(&mut self, p: Pt, dy: f32, cx: &mut Cx) {
        if self.sheet.is_some() || self.menu.is_some() {
            return;
        }
        if self.page == Page::Settings && self.lay.read.contains(p) {
            self.page_scroll = (self.page_scroll - dy * 60.0).clamp(0.0, (self.page_h - self.lay.read.h).max(0.0));
        } else if self.lay.read.contains(p) {
            if let Some(r) = self.reading.as_mut() {
                r.scroll = (r.scroll - dy * 60.0).clamp(0.0, r.max_scroll);
            }
        } else if self.lay.nav.contains(p) {
            self.nav_scroll = (self.nav_scroll - dy * 60.0).clamp(0.0, self.lay.nav_max);
        } else if self.lay.list.contains(p) {
            self.list_scroll = (self.list_scroll - dy * ROW_H * 1.5).clamp(0.0, self.lay.list_max);
        }
        cx.repaint();
    }

    fn scroll_reading(&mut self, by: f32) {
        if let Some(r) = self.reading.as_mut() {
            r.scroll = (r.scroll + by).clamp(0.0, r.max_scroll);
        }
    }

    /// Déplace la sélection dans la liste.
    fn step(&mut self, by: i32) {
        if self.shown.is_empty() {
            return;
        }
        let row = self.sel.and_then(|uid| self.shown.iter().position(|&i| self.messages[i].uid == uid));
        let to = match row {
            Some(r) => (r as i32 + by).clamp(0, self.shown.len() as i32 - 1) as usize,
            None => 0,
        };
        if row != Some(to) {
            self.select(to);
        }
    }

    /// Choisit la ligne `row` de la liste.
    fn step_to(&mut self, row: usize) {
        if row < self.shown.len() {
            self.select(row);
        }
    }

    fn key(&mut self, vk: u16, mods: Mods, cx: &mut Cx) -> bool {
        let Mods { ctrl, shift, .. } = mods;
        let letter = |c: char| vk == c as u16;
        if let Some(menu) = self.menu.as_mut() {
            // les flèches passent d'une ligne à l'autre (pas sur les traits), Entrée la choisit
            let real: Vec<usize> = (0..menu.items.len()).filter(|&i| menu.items[i].action.is_some()).collect();
            let at = menu.at_key.and_then(|k| real.iter().position(|&i| i == k));
            match vk {
                K_ESCAPE => self.close_menu(),
                K_DOWN => menu.at_key = real.get(at.map_or(0, |a| (a + 1) % real.len())).copied(),
                K_UP => menu.at_key = real.get(at.map_or(real.len() - 1, |a| (a + real.len() - 1) % real.len())).copied(),
                K_RETURN => {
                    if let Some(i) = menu.at_key {
                        self.click(Id::Menu(i), cx);
                    }
                }
                // Tab passe aussi de ligne en ligne (le kit s'en charge)
                K_TAB => return false,
                _ => {}
            }
            cx.repaint();
            return true;
        }
        if self.sheet.is_some() {
            match vk {
                K_ESCAPE => self.close_sheet(),
                // (a message leaves with Ctrl+Enter, as from its fields: a new line was meant, and the field had lost the keyboard)
                K_RETURN if !ctrl && matches!(self.sheet, Some(Sheet::Compose(_))) => self.win.edit_focus(),
                K_RETURN => self.sheet_ok(cx),
                // Tab va d'une commande de la boîte à l'autre (le kit s'en charge)
                K_TAB => return false,
                _ => {}
            }
            cx.repaint();
            return true;
        }
        match vk {
            // un message qui n'est pas encore parti revient
            _ if letter('Z') && ctrl && self.pending() => {
                self.undo_send();
                return true;
            }
            _ if letter('Z') && ctrl && self.undoable().is_some() => {
                self.take_back();
                return true;
            }
            _ if letter('N') && ctrl => {
                self.compose(forms::Start::New);
                cx.repaint();
                return true;
            }
            _ if vk == 0xBC && ctrl => {
                self.click(Id::Settings, cx);
                return true;
            }
            K_ESCAPE if self.page == Page::Settings => {
                self.page = Page::Mail;
                cx.repaint();
                return true;
            }
            _ if self.page == Page::Settings && vk != K_F5 => return false,
            _ => {}
        }
        let page = (self.lay.read.h - 80.0).max(60.0);
        match vk {
            K_UP if shift => self.pick_step(-1),
            K_DOWN if shift => self.pick_step(1),
            K_HOME if shift => self.pick_step(-(self.shown.len() as i32)),
            K_END if shift => self.pick_step(self.shown.len() as i32),
            K_UP => self.step(-1),
            K_DOWN => self.step(1),
            // fermer ou ouvrir la conversation du message choisi
            K_LEFT | K_RIGHT => {
                if let Some(row) = self.sel.and_then(|uid| self.shown.iter().position(|&i| self.messages[i].uid == uid)) {
                    let head = (0..=row).rev().find(|&r| !self.rows.get(r).is_some_and(|i| i.child)).unwrap_or(row);
                    if vk == K_LEFT && head != row {
                        // le message choisi disparaît dans sa conversation : c'est sa tête qui reste choisie
                        self.fold_thread(head, Some(false));
                        self.step_to(head);
                    } else {
                        self.fold_thread(head, Some(vk == K_RIGHT));
                    }
                }
            }
            K_HOME => self.step(-(self.shown.len() as i32)),
            K_END => self.step(self.shown.len() as i32),
            K_NEXT | K_SPACE => self.scroll_reading(page),
            K_PRIOR => self.scroll_reading(-page),
            K_RETURN if self.sel.is_none() => self.step(0),
            K_DELETE | K_BACK => self.click(Id::Delete, cx),
            K_APPS => {
                if let Some((uid, row)) = self.sel.and_then(|uid| Some((uid, self.shown.iter().position(|&i| self.messages[i].uid == uid)?))) {
                    let at = self.under(Id::Row(row));
                    let uids = if self.picked.is_empty() { vec![uid] } else { self.targets() };
                    self.message_menu(uids, pt(at.x + 60.0, at.y - 30.0));
                }
            }
            K_F5 => self.sync(true),
            K_ESCAPE if !self.picked.is_empty() => self.drop_picks(),
            K_ESCAPE => {
                self.filter.clear();
                self.refilter();
            }
            _ if letter('A') && ctrl && !shift => self.pick_all(),
            _ if letter('A') && ctrl && shift => self.click(Id::Archive, cx),
            _ if letter('V') && ctrl && shift => self.click(Id::MoveTo, cx),
            _ if letter('R') && ctrl => self.compose(forms::Start::Reply { all: shift }),
            _ if letter('L') && ctrl => self.compose(forms::Start::Forward),
            _ if (letter('F') || letter('E') || letter('K')) && ctrl => self.start_search(),
            _ if letter('U') && ctrl => self.click(Id::Unread, cx),
            _ if letter('D') && ctrl => self.click(Id::Flag, cx),
            _ => return false,
        }
        cx.repaint();
        true
    }

    fn edit_key(&mut self, vk: u16, mods: Mods, cx: &mut Cx) {
        match self.edit {
            Some(Editing::Search) => match vk {
                K_ESCAPE => {
                    self.filter.clear();
                    self.refilter();
                    self.end_edit();
                }
                // Entrée ou flèche bas : dans la liste, sur le premier message trouvé
                K_RETURN | K_DOWN | K_TAB => {
                    self.end_edit();
                    self.step(0);
                }
                _ => {}
            },
            Some(Editing::Field(_)) => self.field_key(vk, mods, cx),
            None => {}
        }
        cx.repaint();
    }

    /// Le compte affiché.
    pub fn shown_account(&self) -> Option<usize> {
        self.cur.as_ref().map(|c| c.0).or((!self.boxes.is_empty()).then_some(0)).filter(|b| *b < self.boxes.len())
    }

    /// Le fournisseur du compte affiché, pour expliquer ce qui ne va pas.
    pub fn kind_of(&self, b: usize) -> Kind {
        self.boxes.get(b).map_or(Kind::Other, |mb| mb.account.kind())
    }

    /// The window goes away, for good or for a while: what is being written, and where the window was, stay.
    pub fn on_close(&mut self) {
        self.keep_unsent();
        self.set.win = self.win.placement();
        self.set.save();
    }
}

impl Handler for App {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        self.paint_all(c, cx);
    }

    fn event(&mut self, ev: Event, cx: &mut Cx) {
        match ev {
            Event::MouseMove { p, .. } => {
                self.mouse = p;
                if self.drag.is_some() {
                    return self.pull(p.y);
                }
                let id = self.hit(p);
                if id != self.hover {
                    self.hover = id;
                    cx.repaint();
                }
            }
            Event::MouseDown { p, button, mods, .. } => self.mouse_down(p, button, mods, cx),
            Event::MouseUp { p, button, .. } => {
                self.mouse_up(p, button, cx);
                // (a click takes the keyboard to the window: the open field of a dialog has it back, wherever the click was)
                if self.sheet.is_some() {
                    self.win.edit_focus();
                }
            }
            Event::MouseLeave => {
                if self.drag.is_none() && self.hover.take().is_some() {
                    cx.repaint();
                }
            }
            Event::Wheel { p, dy, .. } => self.wheel(p, dy, cx),
            Event::Key { vk, mods, .. } => {
                if self.key(vk, mods, cx) {
                    cx.handled();
                }
            }
            Event::Active(on) => {
                self.active = on;
                if on {
                    self.seen_notice();
                }
                cx.repaint();
            }
            Event::Resized | Event::Scale => {
                // le champ ouvert suit sa case
                self.place_edit();
                cx.repaint();
            }
            Event::SystemTheme => {
                self.theme = Theme::new(self.set.dark(), Some(self.set.accent_color()));
                cx.repaint();
            }
            Event::Timer(TIMER_SYNC) => self.sync(false),
            Event::Timer(TIMER_KEEP) => {
                self.keep_unsent();
                if !matches!(self.sheet, Some(Sheet::Compose(_))) {
                    cx.timer(TIMER_KEEP, None);
                }
            }
            Event::Opened(text) => {
                #[cfg(feature = "test-hook")]
                {
                    self.served += 1;
                }
                // essais automatiques : la fenêtre ne passe pas devant
                self.come_back();
                if std::env::var_os("PLUME_MAIL_NOACTIVATE").is_none() {
                    self.win.bring_to_front();
                }
                self.compose_to(&text);
                cx.repaint();
            }
            Event::Timer(TIMER_SEND) => self.release(),
            Event::Timer(TIMER_MOVE) => self.commit_moves(false),
            Event::Timer(TIMER_LEAVE) => self.wait_to_leave(),
            Event::Timer(TIMER_ACCOUNTS) => {
                // (at once, not after this event: another try may set it again right here)
                self.win.timer(TIMER_ACCOUNTS, None);
                if self.no_accounts {
                    self.start_accounts();
                    self.ready();
                    cx.repaint();
                } else if self.accounts_owed {
                    self.keep_accounts();
                }
            }
            // Windows goes down, or Plume Suite replaces the program: what is written is kept now. (The messages taken out of
            // a folder a moment ago are still in it: nothing is lost there.)
            Event::EndSession => self.on_close(),
            Event::TaskbarCreated => self.place_icon(),
            Event::Timer(TIMER_SEARCH) => {
                cx.timer(TIMER_SEARCH, None);
                self.search_text();
            }
            Event::Timer(TIMER_PUSH) => {
                cx.timer(TIMER_PUSH, None);
                for (b, folder) in std::mem::take(&mut self.pushed) {
                    if let Some(mb) = self.boxes.get(b) {
                        mb.engine.send(Command::Sync { folder });
                    }
                }
            }
            Event::Timer(TIMER_TOAST) => {
                self.toast = None;
                cx.timer(TIMER_TOAST, None);
                cx.repaint();
            }
            Event::EditChanged(text) => {
                match self.edit {
                    Some(Editing::Search) => {
                        self.filter = text;
                        self.refilter();
                        // le texte des messages : un peu après la dernière touche, pour ne pas chercher à chaque lettre
                        cx.timer(TIMER_SEARCH, if self.filter.trim().chars().count() >= 2 { Some(450) } else { None });
                    }
                    Some(Editing::Field(i)) => self.field_changed(i, text),
                    None => {}
                }
                cx.repaint();
            }
            Event::EditKey { vk, mods } => self.edit_key(vk, mods, cx),
            Event::EditBlur => {
                // le champ de recherche se referme quand on le quitte ; ceux d'une boîte de dialogue restent
                if self.edit == Some(Editing::Search) {
                    self.end_edit();
                }
            }
            Event::Close => {
                self.on_close();
                self.drop_icon();
            }
            _ => {}
        }
        // un message revenu attendait que la place soit libre ; an account to remove, that no dialog was open
        self.bring_next();
        self.part_ways(false);
    }

    fn area(&self, p: Pt) -> Area {
        match self.hits.at(p) {
            Some(Id::Max) => Area::MaxButton,
            Some(Id::Min | Id::Close) => Area::Control,
            Some(Id::SheetDim) if p.y < TITLE_H => Area::Caption,
            Some(_) => Area::Client,
            None if p.y < TITLE_H => Area::Caption,
            None => Area::Client,
        }
    }

    fn cursor(&self, _p: Pt) -> Cursor {
        Cursor::Arrow
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

/// La zone de texte d'un champ dessiné : un peu en retrait de son cadre.
pub fn text_of(field: Rect) -> Rect {
    rect(field.x + 10.0, field.y, (field.w - 20.0).max(10.0), field.h)
}

/// Un paragraphe cité : combien de fois (« > > » : deux), et ce qu'il dit sans ses « > ».
pub fn unquote(line: &str) -> (usize, &str) {
    let (mut depth, mut rest) = (0, line);
    while let Some(r) = rest.strip_prefix('>') {
        depth += 1;
        rest = r.strip_prefix(' ').unwrap_or(r);
    }
    (depth, rest)
}

/// Les passages cités d'un message, avec la ligne qui les annonce (« Ann a écrit : »). Un message qui n'est qu'une
/// citation n'en a pas : tout serait caché.
fn quotes(lines: &[String]) -> Vec<Quote> {
    let mut out: Vec<Quote> = vec![];
    let mut k = 0;
    while k < lines.len() {
        if !lines[k].starts_with('>') {
            k += 1;
            continue;
        }
        let mut from = k;
        while k < lines.len() && lines[k].starts_with('>') {
            k += 1;
        }
        // l'annonce : la ligne non vide juste au-dessus, si elle finit par « : » (et sa première moitié, si elle est coupée)
        let above = (0..from).rev().take(2).find(|&i| !lines[i].trim().is_empty());
        if let Some(i) = above.filter(|&i| lines[i].trim_end().ends_with([':', '：']) && lines[i].chars().count() < 200) {
            from = i;
            if lines[i].chars().count() < 24 && i > 0 && lines[i - 1].contains('@') {
                from = i - 1;
            }
        }
        out.push(Quote { from, to: k, open: false });
    }
    let inside = |i: usize| out.iter().any(|q| (q.from..q.to).contains(&i));
    if (0..lines.len()).any(|i| !inside(i) && !lines[i].trim().is_empty()) { out } else { vec![] }
}

/// Les premiers mots d'un message, sur une ligne : sans ce qu'il cite, ni les adresses web entières.
fn preview(text: &str) -> String {
    let lines: Vec<String> = text.lines().take(60).map(|l| l.chars().take(300).collect()).collect();
    let cited = quotes(&lines);
    let mut out = String::new();
    for (_, line) in lines.iter().enumerate().filter(|(i, _)| !cited.iter().any(|q| (q.from..q.to).contains(i))) {
        for word in unquote(line).1.split_whitespace().filter(|w| !w.trim_start_matches(['(', '<']).starts_with("http")) {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(word);
        }
        if out.chars().count() >= PREVIEW_MOST {
            break;
        }
    }
    out.chars().take(PREVIEW_MOST).collect()
}

/// Le texte d'un message, ligne par ligne, prêt à dessiner : une ligne immense se coupe, un texte immense s'arrête
/// (vrai : il a été coupé). La fenêtre ne doit pas se figer pour un message.
fn paragraphs(text: &str) -> (Vec<String>, bool) {
    let mut out = vec![];
    for line in text.lines() {
        let mut rest = line;
        loop {
            if out.len() == LINES_MOST {
                return (out, true);
            }
            match rest.char_indices().nth(LINE_MOST) {
                Some((cut, _)) => {
                    out.push(rest[..cut].to_string());
                    rest = &rest[cut..];
                }
                None => {
                    out.push(rest.to_string());
                    break;
                }
            }
        }
    }
    (out, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_is_kept() {
        for (l, code, _) in plume_ui::lang::ALL {
            // a code of the menu stays as it is, and is that language
            assert_eq!(lang_code(code), code);
            assert_eq!(plume_ui::lang::Lang::parse(lang_code(code)), Some(l));
        }
        assert_eq!(lang_code("FR"), "fr");
        for other in ["auto", "system", "", "xx"] {
            assert_eq!(lang_code(other), "auto", "{other}");
        }
    }

    #[test]
    fn links_show_where_they_lead() {
        assert_eq!(real_address("https://example.com/a?b").unwrap(), ("example.com".into(), "https://example.com/a?b".into()));
        assert_eq!(real_address("https://bank.example@evil.example/x").unwrap().0, "evil.example");
        assert_eq!(real_address("https://bank.example\\@evil.example/x").unwrap().0, "bank.example");
        assert_eq!(real_address("http://EXAMPLE.com:8080").unwrap(), ("example.com".into(), "http://example.com:8080".into()));
        // des lettres cyrilliques qui imitent « paypal »
        assert!(real_address("https://\u{440}aypal.com/").unwrap().0.starts_with("xn--"));
        let look = |url: &str| needs_a_look(url, &real_address(url).unwrap().0);
        assert!(look("https://bank.example@evil.example/") && look("https://10.0.0.1/") && look("https://\u{440}aypal.com/"));
        assert!(look(&format!("https://example.com/{}", "a".repeat(100))) && !look("https://example.com/notes?id=1"));
        assert!(real_address("mailto:x").is_none() && real_address("https://").is_none());
        assert_eq!(
            links_in("see (https://a.example/x), HTTP://b.example/y. ann@c.example; file:///c:/x javascript:alert(1)"),
            ["https://a.example/x", "HTTP://b.example/y", "ann@c.example"]
        );
    }

    #[test]
    fn quotes_are_found_and_folded() {
        let lines = |t: &str| paragraphs(t).0;
        let q = |from, to| Quote { from, to, open: false };
        // la ligne qui annonce la citation se replie avec elle, même coupée en deux
        assert_eq!(quotes(&lines("Yes.\n\nOn Monday, Ann wrote:\n> one\n>\n> two\n\nBye")), [q(2, 6)]);
        assert_eq!(quotes(&lines("Yes.\n\nOn Mon, Ann <ann@example.com>\nwrote:\n\n> one")), [q(2, 6)]);
        assert_eq!(quotes(&lines("a\n> one\nb\n> two")), [q(1, 2), q(3, 4)]);
        // rien d'autre que du cité : rien ne se replie
        assert!(quotes(&lines("Ann wrote:\n> one\n> two")).is_empty() && quotes(&lines("no quote")).is_empty());
        assert_eq!((unquote("> > two"), unquote(">one"), unquote("none")), ((2, "two"), (1, "one"), (0, "none")));
    }

    #[test]
    fn first_words_say_what_is_new() {
        assert_eq!(preview("Hello Sam,\n\n  The hall   is free.\n\n> old text\n"), "Hello Sam, The hall is free.");
        assert_eq!(preview("See https://example.com/x (https://example.com/y) now"), "See now");
        // seulement une citation (un transfert) : ses premiers mots à elle
        assert_eq!(preview("Ann wrote:\n> The hall is free."), "Ann wrote: The hall is free.");
        assert_eq!((preview(""), preview(&"mot ".repeat(400)).chars().count()), (String::new(), PREVIEW_MOST));
    }

    #[test]
    fn long_messages_are_cut_for_display() {
        assert_eq!(paragraphs("a\n\nb"), (vec!["a".into(), "".into(), "b".into()], false));
        let (lines, cut) = paragraphs(&"é".repeat(LINE_MOST * 2 + 5));
        assert_eq!((lines.len(), lines[2].chars().count(), cut), (3, 5, false));
        let (lines, cut) = paragraphs(&"x\n".repeat(LINES_MOST + 10));
        assert!(lines.len() == LINES_MOST && cut);
    }
}
