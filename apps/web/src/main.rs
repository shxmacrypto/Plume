// Plume — navigateur ultra-léger : Rust + WebView2 système, UI style iOS, onglets avec économiseur de mémoire,
// coffre à mots de passe chiffré, import de profils, extensions Chrome, bloqueur de pubs, mode lecture…
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![recursion_limit = "512"]

mod adblock;
mod address;
mod bicon;
mod bookfile;
mod clip;
mod defbrowser;
mod devtools;
mod dlwatch;
mod engine;
mod ext;
mod extupd;
mod feats07;
mod frames;
mod guard;
mod hello;
mod i18n;
mod i18n_more;
mod import;
mod look07;
mod marks;
mod media;
mod menus;
mod perf;
mod popups;
mod priv07;
mod pwgen;
mod recover;
mod search;
mod settings;
mod setup;
mod site07;
mod sqlite;
mod store;
mod tabs07;
mod tools07;
mod ubol;
mod update;
mod vault;
mod zoom;

use serde_json::{Value, json};
use std::sync::RwLock;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::PathBuf,
    sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tabs07::WinX;
use tao::{
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget},
    platform::windows::{IconExtWindows, WindowBuilderExtWindows, WindowExtWindows},
    window::{Icon, ResizeDirection, Window, WindowBuilder},
};
use webview2_com::{
    AcceleratorKeyPressedEventHandler, AddScriptToExecuteOnDocumentCreatedCompletedHandler, BrowserExtensionEnableCompletedHandler,
    BrowserExtensionRemoveCompletedHandler, BytesReceivedChangedEventHandler, ContainsFullScreenElementChangedEventHandler, DownloadStartingEventHandler,
    FaviconChangedEventHandler, FocusChangedEventHandler, GetProcessExtendedInfosCompletedHandler, HistoryChangedEventHandler,
    Microsoft::Web::WebView2::Win32::*, NavigationCompletedEventHandler, NavigationStartingEventHandler, ProcessFailedEventHandler,
    ProfileAddBrowserExtensionCompletedHandler, ProfileGetBrowserExtensionsCompletedHandler, SourceChangedEventHandler, StateChangedEventHandler,
    TrySuspendCompletedHandler, WebResourceRequestedEventHandler, WindowCloseRequestedEventHandler,
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        UI::{Controls::Dialogs::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
    core::*,
};
use wry::{
    MemoryUsageLevel, NewWindowResponse, PageLoadEvent, Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows,
    dpi::{PhysicalPosition, PhysicalSize},
};

type Res<T> = std::result::Result<T, String>;

/// Un texte gardé compressé dans l'exe (build.rs), décompressé une fois, au premier usage.
pub fn unpacked(cell: &'static OnceLock<String>, packed: &[u8]) -> &'static str {
    cell.get_or_init(|| String::from_utf8(miniz_oxide::inflate::decompress_to_vec(packed).unwrap_or_default()).unwrap_or_default())
}

/// Interface assemblée à la compilation (un seul document servi par plume://, voir build.rs).
fn ui_html() -> &'static str {
    static CELL: OnceLock<String> = OnceLock::new();
    unpacked(&CELL, include_bytes!(concat!(env!("OUT_DIR"), "/ui.z")))
}
/// Le script ajouté à chaque page (page.js).
fn page_js() -> &'static str {
    static CELL: OnceLock<String> = OnceLock::new();
    unpacked(&CELL, include_bytes!(concat!(env!("OUT_DIR"), "/page.z")))
}
/// Inter, la police de l'interface, servie par plume://ui/inter.ttf : le fichier que l'installeur pose une fois à côté
/// des programmes de Plume (sinon celui du dépôt, pour un programme lancé depuis target\). Sans lui : Segoe UI.
fn inter_font() -> Option<Vec<u8>> {
    let here = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("InterVariable.ttf")));
    // le dépôt seulement hors des versions publiées (build.ps1 pose PLUME_RELEASE : aucun chemin du PC dans l'exe)
    const REPO: Option<&str> = match option_env!("PLUME_RELEASE") {
        Some(_) => None,
        None => Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/fonts/InterVariable.ttf")),
    };
    here.into_iter().chain(REPO.map(std::path::PathBuf::from)).find_map(|p| std::fs::read(p).ok())
}

/// Version (une seule source : Cargo.toml) et dépôt GitHub (vérification des mises à jour).
const VERSION: &str = env!("CARGO_PKG_VERSION");
const REPO: &str = "shxmacrypto/Plume";
/// Onglet détaché : la souris tombe à cet endroit de la nouvelle fenêtre (px logiques), sur son onglet.
const TEAR_GRAB: (f64, f64) = (70.0, 18.0);

/// Les extensions peuvent demander le panneau latéral (chrome.sidePanel), absent de WebView2 : on le fournit.
const SIDE_PANEL_JS: &str = r#"(() => {
  if (location.protocol !== 'chrome-extension:' || !window.chrome) return;
  const ask = (o) => { try { window.ipc.postMessage(JSON.stringify({ c: 'side-open', page: (o && o.path) || '' })); } catch (e) {} return Promise.resolve(); };
  const api = { open: ask, setOptions: () => Promise.resolve(), getOptions: () => Promise.resolve({ enabled: true }),
    setPanelBehavior: () => Promise.resolve(), getPanelBehavior: () => Promise.resolve({ openPanelOnActionClick: false }) };
  try { if (chrome.sidePanel) Object.assign(chrome.sidePanel, { open: ask }); else Object.defineProperty(chrome, 'sidePanel', { value: api, configurable: true }); } catch (e) {}
})();"#;

/// Données de profil hors registre ; tous les réglages viennent de src/settings.json (module settings).
fn defaults() -> Value {
    json!({
        "onboarded": false, "name": "", "mode": "full", "allow": [], "dark": [], "light": [], "never": [],
        "readerSize": 20, "readerTheme": "auto", "zooms": {},
    })
}

#[derive(Debug, Clone, Copy)]
enum Cmd {
    NewTab,
    Private,
    Close,
    Reopen,
    Next,
    Prev,
    Nth(usize),
    Last,
    Focus,
    Star,
    BmBar,
    Dev,
    History,
    Downloads,
    Reader,
    UiDev,
    NewWindow,
    PageFocus,
    Tasks,
    Palette,
    TabSearch,
    Split,
    Zen,
    Fullscreen,
    Space(usize),
    Zoom0,
}

/// Origine d'un raccourci clavier : l'interface d'une fenêtre ou un onglet.
#[derive(Debug, Clone, Copy)]
enum Who {
    Win(u32),
    Tab(u32),
}

pub(crate) enum Ev {
    Ui(u32, String),
    Page(u32, String, String),
    /// Message d'un cadre (iframe) de l'onglet : (onglet, document du cadre, adresse donnée par WebView2, message)
    FramePage(u32, frames::FrameAt, String, String),
    Title(u32, String),
    /// address of the page shown (true: it changed without a new document)
    Url(u32, String, bool),
    Loading(u32, bool),
    /// the navigation with this number starts (true) or ends
    Way(u32, u64, bool),
    Fav(u32, String),
    Nav(u32, bool, bool),
    Blocked(u32, String),
    /// window.open / target=_blank après un clic : la page attend la vue qui l'accueille (onglet ou fenêtre popup)
    NewWin(NewWin),
    /// Fenêtre popup (connexion…) : titre de sa page, fermeture par window.close()
    PopTitle(tao::window::WindowId, String),
    PopClose(tao::window::WindowId),
    /// Adresse affichée dans la barre (en lecture seule) d'une fenêtre popup : celle de son document
    PopUrl(tao::window::WindowId, String),
    /// Adresse à ouvrir dans un onglet de la fenêtre `u32`, avec sa provenance (guard::may_open décide)
    Open(u32, String, guard::Src),
    Cmd(Who, Cmd),
    Active(u32, bool),
    Tick,
    Media(Value),
    PopupSize(u32, f64, f64),
    Dl(Value),
    Imported(Value),
    ExtFetched(Res<(String, PathBuf)>),
    /// the extensions WebView2 has (None: it did not answer)
    ExtList(Option<Vec<Value>>),
    ExtAdded(Res<(String, String, PathBuf)>),
    Dev(devtools::Msg),
    Upd(Value),
    /// Mesure mémoire / CPU (badge des onglets, gestionnaire de tâches)
    RamTick,
    Procs(Vec<(u32, i32, Vec<u32>, Vec<String>)>),
    /// Branchement / débranchement du secteur
    Power,
    /// Suite d'un travail fait hors du fil de l'interface (Windows Hello, fuites, cookies…)
    Do(Box<dyn FnOnce(&mut App) + Send>),
    /// Une page entre ou sort du plein écran (vidéo)
    PageFs(u32, bool),
    /// Son qui démarre ou s'arrête dans un onglet (#33)
    Audio(u32, bool),
    /// Navigation vers un site bloqué pendant une session de focus (#34)
    FocusBlock(u32, String),
    /// Téléchargement en attente du choix du dossier (« Enregistrer sous »)
    DlAsk(u32),
    /// Lien passé par un autre lancement de Plume (lien cliqué dans une autre application) : (fenêtre, adresse)
    Remote(u32, String),
    /// Fenêtre déplacée à la souris : (fenêtre, fin du déplacement). Sert quand c'est son seul onglet qu'on tire.
    Moving(u32, bool),
    /// A process behind a view stopped or froze (engine.rs); the number tells which engine the view belongs to
    Fall(Who, engine::Fall, u32),
    /// Windows is closing the session: everything is saved now
    Ending,
}

/// Nouvelle fenêtre demandée par une page : la vue créée (pas encore chargée) revient par `tx` et devient
/// la fenêtre de window.open (vrai objet window, window.opener et postMessage).
pub(crate) struct NewWin {
    opener: u32,
    url: String,
    private: bool,
    /// fenêtre avec taille ou position (connexion Google/Microsoft/Discord, paiement…) : (taille, position) CSS
    popup: Option<PopupGeom>,
    tx: std::sync::mpsc::Sender<Option<SendCore>>,
}

/// Taille et position CSS demandées par window.open.
type PopupGeom = (Option<(f64, f64)>, Option<(f64, f64)>);

/// Vue WebView2 passée au fil du gestionnaire de wry, qui la remet ensuite au fil de l'interface.
pub(crate) struct SendCore(ICoreWebView2);
unsafe impl Send for SendCore {}

/// Fréquence du relevé mémoire (s) ; 0 = arrêté. Un seul fil, créé seulement quand on en a besoin.
static RAM_EVERY: AtomicU32 = AtomicU32::new(0);
static POLLER: AtomicBool = AtomicBool::new(false);

/// Téléchargement qui attend « Enregistrer sous » : arguments de l'événement, report, opération, entrée de la liste.
type DlWait = (ICoreWebView2DownloadStartingEventArgs, ICoreWebView2Deferral, ICoreWebView2DownloadOperation, Value);

thread_local! {
    /// Téléchargements en cours (objets COM, thread UI uniquement) : l'opération suivie est la dernière. Celles d'avant une
    /// coupure (`dl_resumed`) sont gardées avec elle : les relâcher fait taire la nouvelle.
    static DLS: RefCell<HashMap<u32, Vec<ICoreWebView2DownloadOperation>>> = RefCell::new(HashMap::new());
    static DL_WAIT: RefCell<HashMap<u32, DlWait>> = RefCell::new(HashMap::new());
    /// Téléchargements coupés au dernier passage de `dl_give_up`.
    static DL_CUT: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
    /// Downloads just told to go on: the engine may announce one again as a new one (`dl_resumed`).
    static DL_GO: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
}
pub static DL_ID: AtomicU32 = AtomicU32::new(0);
/// Demander où enregistrer chaque fichier (réglage dlAsk), lu par l'événement DownloadStarting.
static DL_ASK: AtomicBool = AtomicBool::new(true);

struct Tab {
    id: u32,
    view: Option<WebView>,
    url: String,
    title: String,
    fav: String,
    loading: bool,
    back: bool,
    fwd: bool,
    last: Instant,
    private: bool,
    group: u32,
    blocked: u32,
    info: Option<Value>,
    speaking: bool,
    pinned: bool,
    /// formulaire commencé et pas envoyé (#3)
    dirty: bool,
    /// caméra ou micro en cours d'utilisation (#3)
    call: bool,
    /// mémoire du processus de rendu (#1), en octets
    ram: u64,
    /// dernière visite (ms), gardée dans la session (#8)
    lv: u64,
    /// conteneur (#19), 0 = aucun
    cont: u32,
    /// traqueurs bloqués sur la page : (domaine, nombre) (#21)
    bl: Vec<(String, u32)>,
    /// couleur du site (theme-color) pour la teinte adaptative (#26)
    tint: Option<String>,
    /// son (#33) : 0 aucun, 1 en lecture, 2 en pause après avoir joué
    audio: u8,
    muted: bool,
    /// coupé d'office à l'ouverture en arrière-plan (retrouve le son à la première visite)
    auto_muted: bool,
    /// vidéo en Picture-in-Picture (#32) : l'onglet ne doit pas être suspendu
    pip: bool,
    /// onglet ouvert par un lien d'un autre onglet (fermé s'il ne sert qu'à un téléchargement)
    opener: u32,
    /// the tab that was in front when it was opened behind it: the next one opened from there comes after
    from: u32,
    /// autorisations demandées par le site affiché : (origine, autorisation) (panneau du site)
    asked: Vec<(String, i32)>,
    /// origine dont le certificat a été refusé par le moteur
    bad_cert: Option<String>,
    /// l'adresse vient d'un document affiché (false : onglet ouvert par window.open, rien n'est encore chargé ;
    /// la barre montre alors about:blank, jamais l'adresse demandée)
    committed: bool,
    /// last address the page announced (`url` already holds the next one when the person types an address)
    shown: String,
    /// numéro du document affiché (change à chaque nouveau document) : un remplissage différé vise ce document-là
    nav: u64,
    /// identifiants à enregistrer proposés par la page de cet onglet (« Enregistrer le mot de passe ? »)
    pend_pw: Option<Value>,
    /// page de blocage du mode focus : l'onglet garde l'adresse du site en pause
    focus_url: Option<String>,
    /// id WebView2 du script de configuration de la vue (un seul par vue, remplacé à chaque changement)
    cfg_js: String,
    /// the process of its page stopped: loaded again when the tab is on screen (engine.rs)
    dead: bool,
    /// when its page last stopped while it was on screen
    fell: Option<Instant>,
    /// how many times the engine did not make its view (engine.rs)
    tries: u8,
    /// number of the navigation on its way (0: asked for, not started yet): the page is not suspended before its end
    way: Option<u64>,
    /// the zoom Plume gave its view (zoom.rs): another one comes from the person
    zoom: f64,
    /// last visit written for an address its page took without a new document, and when (ms)
    step: Option<(String, u64)>,
}

impl Tab {
    fn new(id: u32, url: String, title: String, fav: String) -> Self {
        Tab {
            id,
            view: None,
            url,
            title,
            fav,
            loading: false,
            back: false,
            fwd: false,
            last: Instant::now(),
            private: false,
            group: 0,
            blocked: 0,
            info: None,
            speaking: false,
            pinned: false,
            dirty: false,
            call: false,
            ram: 0,
            lv: now_ms(),
            cont: 0,
            bl: vec![],
            tint: None,
            audio: 0,
            muted: false,
            auto_muted: false,
            pip: false,
            opener: 0,
            from: 0,
            asked: vec![],
            bad_cert: None,
            committed: true,
            shown: String::new(),
            nav: 0,
            pend_pw: None,
            focus_url: None,
            cfg_js: String::new(),
            dead: false,
            fell: None,
            tries: 0,
            way: None,
            zoom: 1.0,
            step: None,
        }
    }

    /// Another document in its page: nothing said by the one before counts any more.
    fn new_document(&mut self) {
        self.nav += 1;
        self.blocked = 0;
        self.bl.clear();
        self.speaking = false;
        self.dirty = false;
        self.call = false;
        // page rechargée : elle suit les choix faits dans le panneau du site
        if self.info.as_ref().is_some_and(|x| x["k"] == "site" || x["k"] == "hung") {
            self.info = None;
        }
    }

    /// It leaves the screen: its idle time starts now. (A tab of a restored session, never shown since, has no page: its
    /// last visit stays the one of the session.)
    fn left(&mut self) {
        self.last = Instant::now();
        if self.view.is_some() || internal(&self.url) {
            self.lv = now_ms();
        }
    }

    /// Its page is gone: nothing plays, loads or waits in it any more.
    fn still(&mut self) {
        self.loading = false;
        self.way = None;
        self.audio = 0;
        self.speaking = false;
        self.dirty = false;
        self.call = false;
        self.pip = false;
        self.ram = 0;
    }

    /// Its page is followed without being on screen: a video of its own window, a page read aloud (the voice is Windows', not
    /// a sound of the page), and what it plays when `sound` counts.
    fn heard(&self, sound: bool) -> bool {
        self.pip || self.speaking || (sound && self.audio == 1)
    }

    /// The tab as `closed` keeps it, for "Reopen closed tab" (nothing for an empty or InPrivate one).
    fn to_reopen(&self) -> Option<Value> {
        (!self.url.is_empty() && !self.private).then(|| json!({"u": self.url, "t": self.title, "f": self.fav, "c": self.cont}))
    }

    /// Le mot de passe tapé en attente d'« Enregistrer » est oublié (et effacé de la mémoire).
    fn forget_pw(&mut self) {
        if let Some(mut p) = self.pend_pw.take() {
            vault::wipe(&mut p);
        }
    }

    /// Adresse montrée à l'interface : celle du document affiché.
    fn shown(&self) -> &str {
        if self.committed { &self.url } else { "about:blank" }
    }
}

/// État propre à une fenêtre (les autres fenêtres sont rangées ici, la fenêtre courante vit dans App).
struct Win {
    ui: WebView,
    tabs: Vec<Tab>,
    window: Window,
    wid: u32,
    active: usize,
    ui_h: f64,
    side_w: f64,
    overlay: bool,
    ui_ready: bool,
    was_max: bool,
    dev: devtools::DevTools,
    private_win: bool,
    popup: Option<WebView>,
    sidep: Option<WebView>,
    sidep_ext: Value,
    side_r: f64,
    x: WinX,
}

/// What a saved session keeps of a window: the tabs of all its spaces (no empty nor InPrivate one), the one in front, the
/// space on screen. None: nothing to keep.
fn kept_window(tabs: &[Tab], active: usize, x: &WinX) -> Option<Value> {
    let keep = |t: &&Tab| !t.url.is_empty() && !t.private;
    let one = |t: &Tab, sp: u32| json!({"u": t.url, "t": t.title, "f": t.fav, "g": t.group, "pin": t.pinned, "lv": t.lv, "sp": sp, "c": t.cont});
    let mut s: Vec<Value> = tabs.iter().filter(keep).map(|t| one(t, x.space)).collect();
    for (sp, st, _) in &x.stash {
        s.extend(st.iter().filter(keep).map(|t| one(t, *sp)));
    }
    let active = tabs[..active.min(tabs.len())].iter().filter(keep).count();
    (!s.is_empty()).then(|| json!({"session": s, "active": active, "space": x.space}))
}

/// Addresses of one page (no new document) that follow each other faster than this (ms) are one visit.
const STEP_MS: u64 = 3000;

/// Puts the visit `v` at the top of the history, with the count of its address. `instead`: it takes the place of the
/// visit just written for that address.
fn visit(history: &mut Vec<Value>, instead: Option<&str>, mut v: Value) {
    let count = |h: &Value| h["c"].as_u64().unwrap_or(1);
    if let Some(p) = instead.and_then(|u| history.iter().position(|h| h["u"] == u)) {
        match count(&history[p]) {
            0 | 1 => drop(history.remove(p)),
            c => history[p]["c"] = json!(c - 1),
        }
    }
    let c = history.iter().position(|h| h["u"] == v["u"]).map_or(0, |p| count(&history.remove(p)));
    v["c"] = json!(c + 1);
    history.insert(0, v);
    history.truncate(3000);
}

/// Where an address opens: a tab in front, a tab behind, a window of its own.
#[derive(Clone, Copy, PartialEq)]
enum How {
    Front,
    Behind,
    Window,
}

/// Demande d'ouverture de fenêtre (traitée dans la boucle, qui seule peut créer des fenêtres).
struct WinReq {
    url: Option<String>,
    private: bool,
    tab: Option<Tab>,
    restore: Vec<Value>,
    active: usize,
    /// coin haut-gauche voulu (onglet lâché hors de la bande) ; sinon décalé de la fenêtre courante
    pos: Option<tao::dpi::PhysicalPosition<i32>>,
    /// espace affiché par la fenêtre restaurée
    space: u32,
}

struct App {
    window: Window,
    wid: u32,
    next_wid: u32,
    private_win: bool,
    popup: Option<WebView>,
    sidep: Option<WebView>,
    sidep_ext: Value,
    side_r: f64,
    popup_anchor: f64,
    popup_ext: String,
    popup_at: Instant,
    ovr_full: bool,
    ovr_rects: Vec<[f64; 4]>,
    /// état 0.7 propre à la fenêtre courante (espace, écran partagé, coup d'œil)
    x: WinX,
    /// espaces de travail (#7), archive (#8), sessions (#12), notes (#13 ; None = coffre verrouillé)
    spaces: Vec<Value>,
    archive: Vec<Value>,
    sessions: Vec<Value>,
    notes: Option<Value>,
    others: Vec<Win>,
    want_window: Vec<WinReq>,
    /// Fenêtres popup ouvertes par les pages (connexion…), hors des fenêtres de Plume : (fenêtre, vue, ligne
    /// d'adresse en lecture seule)
    popwins: Vec<(Window, WebView, isize)>,
    /// Prochain build_view : vue vide (window.open la remplit), sans navigation
    adopt_blank: bool,
    proxy: EventLoopProxy<Ev>,
    ui: WebView,
    env: ICoreWebView2Environment,
    tabs: Vec<Tab>,
    active: usize,
    next_id: u32,
    closed: Vec<Value>,
    /// conteneur imposé au prochain onglet (#19)
    open_cont: Option<u32>,
    /// conteneurs dont le profil a reçu les extensions cette session
    cont_ext: std::collections::HashSet<u32>,
    /// extensions removed since the start: also from the containers opened later
    ext_gone: Vec<String>,
    /// sites visités (conteneur, domaine) à effacer à la fermeture (#20)
    visited: std::collections::HashSet<(u32, String)>,
    hello_busy: bool,
    /// image du jour (#27) : {date, credit, link}
    daily: Value,
    daily_busy: bool,
    daily_try: Option<Instant>,
    /// change quand l'image de la nouvelle page change (l'interface la recharge)
    ntp_v: u64,
    /// météo en cache (#28) : (ville|unité|langue, quand, données)
    wx: Option<(String, Instant, Value)>,
    wx_busy: bool,
    /// liste de tâches de la nouvelle page (#28), chargée à la première demande
    todo: Value,
    /// CSS / JS par site (#29) : {domaine: {css, js, on}}
    custom: Value,
    /// session de focus (#34) : {phase, end} ; génération du minuteur en cours
    focus: Value,
    focus_gen: u64,
    bookmarks: Vec<Value>,
    history: Vec<Value>,
    groups: Vec<Value>,
    downloads: Vec<Value>,
    cfg: Value,
    vault: vault::Vault,
    /// réponses que Plume a demandées à une page (export, lire plus tard, pipette, rapport) : acceptées une fois
    asks: guard::Asks,
    /// onglets en arrière-plan ouverts par une page (au clic) : pas plus de quelques-uns à la suite
    rate: guard::Rate,
    /// extension téléchargée qui attend l'accord de la personne (barre « Ajouter … ? ») : son dossier
    ext_pending: Option<PathBuf>,
    /// new versions of the extensions of the store (extupd.rs)
    ext_upd: extupd::Check,
    /// extension being added (its final folder): the installed copy waits in `<folder>.old` for WebView2's answer
    ext_swap: Option<PathBuf>,
    pw_hosts: Vec<String>,
    pw_used: Instant,
    /// The password copied last, while it may still be on the clipboard (clip.rs).
    copied: Option<u32>,
    exts: Vec<Value>,
    ext_meta: Value,
    ext_dir: PathBuf,
    ext_on: bool,
    /// the first list of WebView2's extensions of this session was compared with `ext_meta` (ext.rs)
    ext_seen: bool,
    /// uBlock Origin Lite by default (ubol.rs)
    ubol_run: ubol::Run,
    eco: bool,
    ui_h: f64,
    side_w: f64,
    overlay: bool,
    file: Option<PathBuf>,
    quit: bool,
    ui_ready: bool,
    was_max: bool,
    dev: devtools::DevTools,
    /// Dernier état de la mise à jour (rejoué aux fenêtres qui s'ouvrent)
    upd: Value,
    upd_busy: bool,
    /// la vérification automatique du démarrage a eu lieu
    upd_auto: bool,
    /// fenêtre déplacée en tirant son seul onglet (elle peut rejoindre une autre fenêtre)
    drag_tab: Option<u32>,
    /// fenêtre qui montre où l'onglet glissé arriverait
    tab_over: Option<u32>,
    /// Réglages au démarrage : ceux marqués « rs » ne s'appliquent qu'après un redémarrage
    boot: Value,
    /// Statistiques d'économies (#6), stats.json
    stats: Value,
    stats_dirty: bool,
    /// Économie de batterie active (#2) / connexion limitée
    batt: bool,
    metered: bool,
    tasks_open: bool,
    cpu_prev: HashMap<u32, (u64, Instant)>,
    procs: Value,
    /// Plume ouvre les liens https (navigateur par défaut), relu quand une fenêtre reprend le focus
    is_default: bool,
    /// onglet d'origine du prochain onglet ouvert par un lien
    next_opener: u32,
    /// pages d'onglets fermés gardées (cachées) jusqu'à la fin de leurs téléchargements : (fenêtre, onglet, vue)
    dl_keep: Vec<(u32, u32, WebView)>,
    /// what Plume Web has to say above the page until it is read, the first one shown: {k, …} (`renderNote` in app.js)
    bars: Vec<Value>,
    /// tabs of a session that ended badly and are not open: offered until the person answers
    lost: Vec<Value>,
    /// the last normal window, closed while InPrivate ones stay: its tabs are the session of the next start
    kept: Option<Value>,
    engine: engine::State,
    /// a save is already on its way (`save_soon`)
    soon: Cell<bool>,
    /// Windows is closing the session and everything is saved (priv07.rs, `session_ends`)
    ending: bool,
    _ctx: WebContext,
}

/// The theme in use: this app's own setting, or Plume Suite's choice (Settings > Appearance) while it says "system".
fn theme_of(cfg: &serde_json::Value) -> &'static str {
    use plume_ui::look::Mode;
    match (cfg["theme"].as_str().unwrap_or("system"), plume_ui::look::hub().mode) {
        ("light", _) | ("system", Mode::Light) => "light",
        ("dark", _) | ("system", Mode::Dark) => "dark",
        _ => "system",
    }
}

/// Plume Suite's choice for the interface: a theme and an accent colour, each empty when it leaves that to this app
/// (the page uses them while its own Theme and Accent settings are on their defaults).
fn hub_look() -> serde_json::Value {
    use plume_ui::look::{Accent, Mode};
    let hub = plume_ui::look::hub();
    let theme = match hub.mode {
        Mode::Light => "light",
        Mode::Dark => "dark",
        Mode::System => "",
    };
    let accent = match hub.accent {
        Accent::Default => None,
        _ => plume_ui::look::accent(None),
    };
    let hex = accent.map(|c| format!("#{:02x}{:02x}{:02x}", (c.r * 255.0).round() as u8, (c.g * 255.0).round() as u8, (c.b * 255.0).round() as u8));
    serde_json::json!({ "theme": theme, "accent": hex.unwrap_or_default(), "glass": hub.glass })
}

fn main() {
    // Lien ou fichier ouvert depuis une autre application : tout ce qui suit --single-argument est l'adresse,
    // et aucune option n'est lue (un lien piégé ne peut pas déclencher --uninstall)
    let single = defbrowser::single_argument();
    let args: Vec<String> = if single.is_some() { vec![] } else { plume_ui::launch::args() };
    let flag = |f: &str| args.iter().any(|a| a == f);
    // started by a Plume Web that closes itself (`--restarted=<its process>`)
    let restarted = args.iter().find_map(|a| a.strip_prefix("--restarted")).map(|a| a.trim_start_matches('=').parse::<u32>().ok());
    // Lancé par PlumeSetup.exe ou par Paramètres › Applications : rien d'autre à faire
    if flag("--register") {
        std::process::exit(if setup::register(flag("--desktop")) { 0 } else { 1 });
    }
    if flag("--uninstall") {
        std::process::exit(setup::uninstall(flag("--quiet")));
    }
    let cli_url = single.or_else(|| args.iter().find(|a| !a.starts_with("--")).cloned()).filter(|u| !u.trim().is_empty());
    // un seul démarrage à la fois par profil : si un autre Plume démarre, on attend que sa fenêtre soit prête
    let start = defbrowser::start_lock();
    // Plume déjà ouvert sur ce profil : il ouvre le lien (ou passe au premier plan) et ce lancement s'arrête
    if restarted.is_none() && defbrowser::hand_off(cli_url.as_deref().unwrap_or("")) {
        return;
    }
    if restarted.is_none() {
        setup::wait_for_the_one_closing(); // it still clears and writes the files read below
    }
    setup::mark_running();
    std::thread::spawn(|| {
        import::sweep();
        if setup::installed() {
            setup::cleanup();
        }
    });
    match restarted {
        Some(Some(pid)) => engine::wait_for_end(pid), // l'ancienne instance a fini d'écrire et libère le profil
        Some(None) => std::thread::sleep(Duration::from_millis(1500)),
        None => {}
    }

    let dir = std::env::var("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Plume")).unwrap_or_else(|_| std::env::temp_dir().join("Plume"));
    let _ = std::fs::create_dir_all(&dir);
    if let Some(d) = setup::sandbox_downloads() {
        let _ = std::fs::create_dir_all(d);
    }
    let file = dir.join("plume.json");
    let (mut saved, mut origin) = store::state(&file);
    // held by another program: nothing is known of what is in it, so nothing starts without the person's choice
    while origin == store::Origin::Held {
        i18n::set("auto");
        let msg = i18n::tr(
            "Plume Web can't read its data file (plume.json): another program is using it.\n\nTry again, or continue without your tabs, favorites and settings? They stay in the file, and nothing you change this time will be kept.",
        );
        match unsafe { MessageBoxW(None, &HSTRING::from(msg), w!("Plume"), MB_CANCELTRYCONTINUE | MB_ICONWARNING | MB_SETFOREGROUND) } {
            IDTRYAGAIN => (saved, origin) = store::state(&file),
            IDCONTINUE => break,
            _ => return,
        }
    }
    let mut cfg = defaults();
    if let (Some(c), Some(s)) = (cfg.as_object_mut(), saved["cfg"].as_object()) {
        for (k, v) in s {
            c.insert(k.clone(), v.clone());
        }
    }
    if saved["cfg"].is_null() && saved["bmbar"].is_boolean() {
        cfg["bmbar"] = saved["bmbar"].clone(); // réglage d'une version précédente
    }
    if saved["cfg"].is_null() {
        cfg["cfgV"] = json!(settings::SCHEMA); // premier lancement : rien à migrer
    }
    if origin == store::Origin::Held {
        cfg["onboarded"] = json!(true); // somebody known, whose settings cannot be read this time: no first-run page
    }
    settings::migrate(&mut cfg);
    i18n::set(cfg["lang"].as_str().unwrap_or("auto"));
    let eco = args.iter().any(|a| a == "--eco") || cfg["eco"].as_bool().unwrap_or(false);
    let ext_on = cfg["ext"].as_bool().unwrap_or(true);
    adblock::ON.store(cfg["ab"].as_bool().unwrap_or(true), Ordering::Relaxed);
    *adblock::ALLOW.write().unwrap() = strs(&cfg["allow"]);
    DL_ASK.store(cfg["dlAsk"] != false, Ordering::Relaxed);

    let event_loop = EventLoopBuilder::<Ev>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let window = make_window(&event_loop, None, theme_of(&cfg) != "light", &proxy, 1).expect("window");

    let mut ctx = WebContext::new(Some(dir.clone()));

    // Flags Chromium : moins de RAM / CPU / réseau en arrière-plan. SmartScreen reste actif (sites de
    // hameçonnage, téléchargements malveillants) : le « msSmartScreenProtection » des réglages par défaut de wry
    // vise les applications, pas un navigateur.
    let mut flags = String::from(
        "--disable-features=msWebOOUI,msPdfOOUI,msEdgeTranslate,\
Translate,MediaRouter,OptimizationHints,SpareRendererForSitePerProcess,\
AutofillServerCommunication,InterestFeedContentSuggestions \
--renderer-process-limit=3 --process-per-site --disable-background-networking \
--disable-component-update --disable-sync --disable-breakpad --disable-domain-reliability \
--no-pings --disable-default-apps --allow-insecure-localhost",
    );
    if eco {
        flags.push_str(" --enable-low-end-device-mode --renderer-process-limit=2 --disable-gpu-compositing");
    }
    engine::wait_for_profile(&dir);
    priv07::doh_prefs(&dir, &cfg); // DNS sécurisé (#25) : réglage du moteur, lu à son démarrage
    // (only on a list of containers that is surely the latest: their data cannot be made again)
    if origin == store::Origin::File {
        App::cont_gc(&dir, &cfg);
    }

    ext::recover(&dir.join("extensions")); // an extension's addition cut short: the installed copy as it was
    ubol::apply_staged(&dir.join("extensions")); // a new uBOL version waiting, before WebView2 loads it
    extupd::apply_staged(&dir.join("extensions")); // the same for the extensions of the store
    let made = engine::start(window.hwnd(), || {
        let base = WebViewBuilder::new_with_web_context(&mut ctx).with_additional_browser_args(&flags).with_browser_extensions_enabled(ext_on);
        build_ui(&window, base, &proxy, 1)
    });
    // the person gave up: Plume Web closes, its files as they were
    let Some(ui) = made else { return };
    let env = ui.environment();
    let list = |k: &str| saved[k].as_array().cloned().unwrap_or_default();
    let ext_dir = dir.join("extensions");
    let ext_meta = ext::load_meta(&ext_dir);

    let mut app = App {
        window,
        wid: 1,
        next_wid: 2,
        private_win: false,
        popup: None,
        sidep: None,
        sidep_ext: Value::Null,
        side_r: 0.0,
        popup_anchor: 0.0,
        popup_ext: String::new(),
        popup_at: Instant::now(),
        ovr_full: true,
        ovr_rects: vec![],
        x: WinX::default(),
        spaces: saved["spaces"].as_array().cloned().unwrap_or_default(),
        archive: tabs07::load_json("archive.json", json!([])).as_array().cloned().unwrap_or_default(),
        sessions: tabs07::load_json("sessions.json", json!([])).as_array().cloned().unwrap_or_default(),
        notes: None,
        others: vec![],
        want_window: vec![],
        popwins: vec![],
        adopt_blank: false,
        proxy: proxy.clone(),
        ui,
        env,
        tabs: vec![],
        active: 0,
        next_id: 1,
        closed: vec![],
        open_cont: None,
        cont_ext: Default::default(),
        ext_gone: vec![],
        visited: Default::default(),
        hello_busy: false,
        daily: tabs07::load_json("ntp-daily.json", Value::Null),
        daily_busy: false,
        daily_try: None,
        ntp_v: now_ms(),
        wx: None,
        wx_busy: false,
        todo: Value::Null,
        custom: json!({}),
        focus: Value::Null,
        focus_gen: 0,
        bookmarks: list("bookmarks"),
        history: list("history"),
        groups: list("groups"),
        downloads: vec![],
        vault: vault::Vault::new(dir.join("vault.bin")),
        asks: guard::Asks::default(),
        rate: guard::Rate::default(),
        ext_pending: None,
        ext_upd: Default::default(),
        ext_swap: None,
        pw_hosts: strs(&saved["pwhosts"]),
        pw_used: Instant::now(),
        copied: None,
        exts: vec![],
        ext_meta,
        ubol_run: ubol::Run::new(&ext_dir),
        ext_dir,
        ext_on,
        ext_seen: false,
        eco,
        ui_h: 84.0,
        side_w: 0.0,
        overlay: true, // l'écran de démarrage recouvre la fenêtre
        file: Some(file),
        quit: false,
        ui_ready: false,
        was_max: false,
        dev: devtools::DevTools::default(),
        upd: Value::Null,
        upd_busy: false,
        upd_auto: false,
        drag_tab: None,
        tab_over: None,
        boot: cfg.clone(),
        stats: tabs07::load_json("stats.json", json!({"days": {}})),
        stats_dirty: false,
        batt: false,
        metered: false,
        tasks_open: false,
        cpu_prev: HashMap::new(),
        procs: json!([]),
        is_default: defbrowser::is_default(),
        next_opener: 0,
        dl_keep: vec![],
        bars: vec![],
        lost: vec![],
        kept: None,
        engine: engine::State::new(flags),
        soon: Cell::new(false),
        ending: false,
        cfg,
        _ctx: ctx,
    };
    match origin {
        store::Origin::Backup => app.bar(json!({"k": "backup"})),
        store::Origin::Lost => app.bar(json!({"k": "broken"})),
        store::Origin::Held => app.bar(json!({"k": "held"})),
        _ => {}
    }
    app.apply_profile();
    std::thread::spawn(|| media::sweep(&tabs07::data_file(media::PARTS)));
    app.load_visited();
    app.clear_pending(); // clearing left unfinished at the last exit: done now, before any page loads
    let _ = app.ui.zoom(app.ui_scale());
    app.sync_lite();
    app.update_power();
    app.poller();
    app.load_notes();
    app.sync_keys();
    app.cc_load();
    app.daily_check();

    // Session précédente : onglets restaurés "endormis" (0 Mo) sauf l'actif ; ceux des autres espaces sont rangés
    app.x.space = if app.cfg["spaces"] == true { saved["space"].as_u64().unwrap_or(0) as u32 } else { 0 };
    let restore = app.cfg["restore"].as_bool().unwrap_or(true);
    let falls = recover::opened(&dir, restarted.is_some());
    if restore {
        app.put_tabs(&list("session"));
    }
    app.recover(falls, restore, &saved);
    let restored_active = saved["active"].as_u64().unwrap_or(0) as usize;
    match cli_url {
        Some(u) => {
            let u = app.open_arg(&u);
            app.new_tab(Some(u), true, false)
        }
        // two bad ends in a row right after the start: a restored page may be the cause, so none is loaded
        None if !app.tabs.is_empty() && falls < 2 => app.activate(restored_active.min(app.tabs.len() - 1)),
        None => app.new_tab(None, true, false),
    }
    // autres fenêtres de la session précédente
    if restore {
        for w in list("windows") {
            let s = w["session"].as_array().cloned().unwrap_or_default();
            if !s.is_empty() {
                app.want_window.push(WinReq {
                    url: None,
                    private: false,
                    tab: None,
                    restore: s,
                    active: w["active"].as_u64().unwrap_or(0) as usize,
                    pos: None,
                    space: w["space"].as_u64().unwrap_or(0) as u32,
                });
            }
        }
    }
    app.refresh_exts();

    // Petit fil qui réveille la boucle chaque minute (économiseur de mémoire, verrouillage auto du coffre)
    let tp = app.proxy.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(60));
            if tp.send_event(Ev::Tick).is_err() {
                break;
            }
        }
    });

    // fenêtre prête et boucle sur le point de tourner : les lancements en attente peuvent lui passer leur lien
    drop(start);
    event_loop.run(move |event, target, flow| {
        *flow = ControlFlow::Wait; // ~0 % CPU au repos
        match event {
            Event::WindowEvent { window_id, event, .. } if app.popwins.iter().any(|p| p.0.id() == window_id) => match event {
                WindowEvent::CloseRequested => app.popwins.retain(|p| p.0.id() != window_id),
                WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                    if let Some(p) = app.popwins.iter().find(|p| p.0.id() == window_id) {
                        popup_layout(&p.0, &p.1, p.2);
                    }
                }
                _ => {}
            },
            Event::WindowEvent { window_id, event, .. } => {
                if app.focus_window_id(window_id) {
                    match event {
                        WindowEvent::CloseRequested => app.close_window(),
                        WindowEvent::Focused(true) => {
                            app.check_default(); // retour des Paramètres Windows : Plume est peut-être devenu le navigateur par défaut
                            app.refocus();
                            app.push();
                        }
                        WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => app.relayout(),
                        _ => {}
                    }
                }
            }
            Event::UserEvent(Ev::NewWin(r)) => app.new_win(target, r),
            Event::UserEvent(Ev::PopTitle(w, t)) => {
                if let Some(p) = app.popwins.iter().find(|p| p.0.id() == w) {
                    p.0.set_title(&t);
                }
            }
            Event::UserEvent(Ev::PopClose(w)) => app.popwins.retain(|p| p.0.id() != w),
            Event::UserEvent(Ev::PopUrl(w, u)) => {
                if let Some(p) = app.popwins.iter().find(|p| p.0.id() == w) {
                    popup_address(p.2, &u);
                }
            }
            Event::UserEvent(ev) => app.on_event(ev),
            _ => {}
        }
        while let Some(req) = app.want_window.pop() {
            app.open_window(target, req);
        }
        if app.quit {
            app.on_quit();
            app.uncopy();
            app.vault.lock();
            app.lost.clear(); // closed normally: the offer to bring them back ends here
            app.save();
            store::flush(Duration::from_secs(10));
            recover::closed();
            *flow = ControlFlow::Exit;
        }
    });
}

impl App {
    /* ---------- Fenêtres : la fenêtre courante vit dans App, les autres dans others ---------- */

    fn swap_fields(&mut self, o: &mut Win) {
        use std::mem::swap;
        swap(&mut self.ui, &mut o.ui);
        swap(&mut self.tabs, &mut o.tabs);
        swap(&mut self.window, &mut o.window);
        swap(&mut self.wid, &mut o.wid);
        swap(&mut self.active, &mut o.active);
        swap(&mut self.ui_h, &mut o.ui_h);
        swap(&mut self.side_w, &mut o.side_w);
        swap(&mut self.overlay, &mut o.overlay);
        swap(&mut self.ui_ready, &mut o.ui_ready);
        swap(&mut self.was_max, &mut o.was_max);
        swap(&mut self.dev, &mut o.dev);
        swap(&mut self.private_win, &mut o.private_win);
        swap(&mut self.popup, &mut o.popup);
        swap(&mut self.sidep, &mut o.sidep);
        swap(&mut self.sidep_ext, &mut o.sidep_ext);
        swap(&mut self.side_r, &mut o.side_r);
        swap(&mut self.x, &mut o.x);
    }

    fn bring(&mut self, i: usize) {
        let mut o = self.others.swap_remove(i);
        self.swap_fields(&mut o);
        self.others.push(o);
    }

    fn focus_win(&mut self, wid: u32) -> bool {
        if self.wid == wid {
            return true;
        }
        match self.others.iter().position(|w| w.wid == wid) {
            Some(i) => {
                self.bring(i);
                true
            }
            None => false,
        }
    }

    fn focus_tab(&mut self, id: u32) -> bool {
        if self.idx(id).is_some() {
            return true;
        }
        match self.others.iter().position(|w| w.tabs.iter().any(|t| t.id == id)) {
            Some(i) => {
                self.bring(i);
                true
            }
            None => false,
        }
    }

    fn focus_window_id(&mut self, id: tao::window::WindowId) -> bool {
        if self.window.id() == id {
            return true;
        }
        match self.others.iter().position(|w| w.window.id() == id) {
            Some(i) => {
                self.bring(i);
                true
            }
            None => false,
        }
    }

    /// Crée une fenêtre (vide, avec un onglet déplacé, ou restaurée) et en fait la fenêtre courante.
    fn open_window(&mut self, target: &EventLoopWindowTarget<Ev>, req: WinReq) {
        let pos = req.pos.or_else(|| self.window.outer_position().ok().map(|p| tao::dpi::PhysicalPosition::new(p.x + 36, p.y + 36)));
        let wid = self.next_wid;
        self.next_wid += 1;
        let made = make_window(target, pos, theme_of(&self.cfg) != "light", &self.proxy, wid)
            .and_then(|window| Some((build_ui(&window, WebViewBuilder::new().with_environment(self.env.clone()), &self.proxy, wid).ok()?, window)));
        let Some((ui, window)) = made else { return self.window_failed(req) };
        let mut w = Win {
            ui,
            tabs: vec![],
            window,
            wid,
            active: 0,
            ui_h: 84.0,
            side_w: 0.0,
            overlay: false,
            ui_ready: false,
            was_max: false,
            dev: devtools::DevTools::default(),
            private_win: req.private,
            popup: None,
            sidep: None,
            sidep_ext: Value::Null,
            side_r: 0.0,
            x: WinX::default(),
        };
        self.swap_fields(&mut w);
        self.others.push(w);
        let _ = self.ui.zoom(self.ui_scale());
        if let Some(t) = req.tab {
            if let Some(v) = &t.view {
                let _ = v.reparent(self.window.hwnd());
            }
            self.tabs.push(t);
            self.active = usize::MAX;
            self.activate(0);
        } else if !req.restore.is_empty() {
            self.x.space = if self.cfg["spaces"] == true { req.space } else { 0 };
            self.put_tabs(&req.restore);
            match self.tabs.len() {
                0 => self.new_tab(None, true, false),
                n => self.activate(req.active.min(n - 1)),
            }
        } else {
            let p = req.private;
            self.new_tab(req.url, true, p);
        }
        self.window.set_focus(); // la nouvelle fenêtre passe devant
    }

    /// The window asked for could not be made: what it was to show stays in the current one.
    fn window_failed(&mut self, req: WinReq) {
        if let Some(t) = req.tab.filter(|t| t.private == self.private_win) {
            self.tabs.push(t);
            self.activate(self.tabs.len() - 1);
        } else if !self.private_win {
            self.put_tabs(&req.restore);
            if let Some(u) = req.url.filter(|_| !req.private) {
                self.new_tab(Some(u), true, false);
            }
        }
        self.toast("win-fail");
        self.push();
    }

    /// Tabs of a saved session, asleep: those of the space on screen in the window, the others with their space.
    fn put_tabs(&mut self, list: &[Value]) {
        let spaces = self.cfg["spaces"] == true;
        for t in list {
            let u = str_of(&t["u"]);
            if u.is_empty() {
                continue;
            }
            let id = self.next();
            let mut tab = Tab::new(id, u, str_of(&t["t"]), str_of(&t["f"]));
            tab.group = t["g"].as_u64().unwrap_or(0) as u32;
            tab.pinned = t["pin"] == true;
            tab.lv = t["lv"].as_u64().unwrap_or_else(now_ms);
            let c = t["c"].as_u64().unwrap_or(0) as u32;
            tab.cont = if self.cont_ok(c) { c } else { 0 };
            // (a session kept by hand has no space: its tabs belong to the one on screen)
            let sp = t["sp"].as_u64().filter(|_| spaces).map_or(self.x.space, |s| s as u32);
            if sp == self.x.space {
                self.tabs.push(tab);
            } else {
                match self.x.stash.iter_mut().find(|s| s.0 == sp) {
                    Some(s) => s.1.push(tab),
                    None => self.x.stash.push((sp, vec![tab], 0)),
                }
            }
        }
    }

    /// Every tab: all windows, all their spaces.
    fn every_tab(&self) -> impl Iterator<Item = &Tab> {
        let here = self.tabs.iter().chain(self.x.stash.iter().flat_map(|s| s.1.iter()));
        here.chain(self.others.iter().flat_map(|w| w.tabs.iter().chain(w.x.stash.iter().flat_map(|s| s.1.iter()))))
    }

    fn every_tab_mut(&mut self) -> impl Iterator<Item = &mut Tab> {
        let here = self.tabs.iter_mut().chain(self.x.stash.iter_mut().flat_map(|s| s.1.iter_mut()));
        here.chain(self.others.iter_mut().flat_map(|w| w.tabs.iter_mut().chain(w.x.stash.iter_mut().flat_map(|s| s.1.iter_mut()))))
    }

    /// The tab `id`, in any window and any space.
    fn tab_mut(&mut self, id: u32) -> Option<&mut Tab> {
        self.every_tab_mut().find(|t| t.id == id)
    }

    /// Kept for "Reopen closed tab", the last ones only.
    fn keep_closed(&mut self, tabs: impl IntoIterator<Item = Value>) {
        self.closed.extend(tabs);
        let n = self.closed.len().saturating_sub(25);
        self.closed.drain(..n);
    }

    /// Opens again a page kept by `to_reopen`, in its container (deleted since: as any new tab).
    fn open_kept(&mut self, x: &Value) {
        let c = x["c"].as_u64().unwrap_or(0) as u32;
        self.open_cont = self.cont_ok(c).then_some(c);
        self.new_tab(Some(str_of(&x["u"])), true, false);
    }

    /// Something to say above the page (engine back, tabs to restore…): shown in every window until it is closed.
    fn bar(&mut self, b: Value) {
        self.bars.retain(|x| x["k"] != b["k"]);
        self.bars.push(b);
        self.push_all();
    }

    /// Each window in turn as the current one, the one in use last.
    fn in_every_window(&mut self, mut f: impl FnMut(&mut App)) {
        for w in self.others.iter().map(|w| w.wid).chain([self.wid]).collect::<Vec<_>>() {
            self.focus_win(w);
            f(self);
        }
    }

    fn push_all(&mut self) {
        self.in_every_window(|app| app.push());
    }

    /// Ferme la fenêtre courante (la dernière ferme Plume).
    fn close_window(&mut self) {
        if self.others.is_empty() {
            // les téléchargements en cours s'arrêteraient avec Plume : on demande d'abord
            if self.dl_count() > 0 && !self.confirm_quit() {
                return;
            }
            self.quit = true;
            return;
        }
        self.dev.close();
        // téléchargements lancés dans cette fenêtre (tous ses espaces) : leurs pages passent, cachées, dans la fenêtre suivante
        let busy: Vec<u32> = self.tabs.iter().chain(self.x.stash.iter().flat_map(|s| s.1.iter())).map(|t| t.id).filter(|id| self.dl_running(*id)).collect();
        let mut moving: Vec<(u32, WebView)> = vec![];
        for t in self.tabs.iter_mut().chain(self.x.stash.iter_mut().flat_map(|s| s.1.iter_mut())).filter(|t| busy.contains(&t.id)) {
            if let Some(v) = t.view.take() {
                moving.push((t.id, v));
            }
        }
        if !self.private_win
            && self.others.iter().all(|w| w.private_win)
            && let Some(k) = kept_window(&self.tabs, self.active, &self.x)
        {
            self.kept = Some(k);
        }
        let shut: Vec<Value> = self.x.stash.iter().flat_map(|s| s.1.iter()).chain(self.tabs.iter()).filter_map(Tab::to_reopen).collect();
        self.keep_closed(shut);
        self.tabs.clear();
        let gone = self.wid;
        let mut o = self.others.pop().unwrap();
        self.swap_fields(&mut o);
        let (to, hwnd) = (self.wid, self.window.hwnd());
        for k in self.dl_keep.iter_mut().filter(|k| k.0 == gone) {
            let _ = k.2.reparent(hwnd);
            k.0 = to;
        }
        for (id, v) in moving {
            let _ = v.set_visible(false);
            let _ = v.reparent(hwnd);
            self.dl_keep.push((to, id, v));
        }
        drop(o); // libère l'interface puis la fenêtre
        // dernière fenêtre InPrivate fermée : ses téléchargements terminés ne restent pas dans la liste
        self.dl_forget_private();
        self.gc_groups();
        self.relayout();
        self.push();
        self.save();
    }

    fn next(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }

    /// N'exécute du JS dans l'UI qu'une fois sa page chargée.
    fn js(&self, code: &str) {
        if self.ui_ready {
            let _ = self.ui.evaluate_script(code);
        }
    }

    /// Même chose dans toutes les fenêtres.
    fn js_all(&self, code: &str) {
        self.js(code);
        for w in self.others.iter().filter(|w| w.ui_ready) {
            let _ = w.ui.evaluate_script(code);
        }
    }

    fn toast(&self, msg: &str) {
        self.js(&format!("toast({})", json!(msg)));
    }

    fn scale(&self) -> f64 {
        self.window.scale_factor()
    }

    fn ui_scale(&self) -> f64 {
        let own = self.cfg["uiScale"].as_f64().unwrap_or(1.0).clamp(0.8, 2.0);
        // left at 100 %: the size chosen for every Plume app in Plume Suite (Settings > Appearance)
        if (own - 1.0).abs() < 0.005 { (plume_ui::look::scale() as f64).clamp(0.8, 2.0) } else { own }
    }

    /// Coin de la fenêtre d'un onglet lâché hors de la bande : son onglet arrive sous la souris, et la
    /// fenêtre reste visible sur l'écran où l'onglet a été lâché.
    fn tear_pos(&self) -> Option<tao::dpi::PhysicalPosition<i32>> {
        let k = self.ui_scale() * self.scale();
        let mut p = POINT::default();
        unsafe { GetCursorPos(&mut p) }.ok()?;
        let (mut x, mut y) = (p.x - (TEAR_GRAB.0 * k) as i32, p.y - (TEAR_GRAB.1 * k) as i32);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if unsafe { GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut mi) }.as_bool() {
            let r = mi.rcWork;
            x = x.clamp(r.left, (r.right - (240.0 * k) as i32).max(r.left));
            y = y.clamp(r.top, (r.bottom - (120.0 * k) as i32).max(r.top));
        }
        Some(tao::dpi::PhysicalPosition::new(x, y))
    }

    fn win_hwnd(&self, wid: u32) -> Option<isize> {
        if wid == self.wid {
            return Some(self.window.hwnd());
        }
        self.others.iter().find(|w| w.wid == wid).map(|w| w.window.hwnd())
    }

    /// JS dans l'interface d'une fenêtre précise (courante ou non).
    fn js_win(&self, wid: u32, code: &str) {
        if wid == self.wid {
            self.js(code);
        } else if let Some(w) = self.others.iter().find(|w| w.wid == wid && w.ui_ready) {
            let _ = w.ui.evaluate_script(code);
        }
    }

    /// Fenêtre (autre que `src`) dont la barre d'onglets est sous la souris et visible à cet endroit :
    /// (fenêtre, x, y dans son interface, px CSS). `skip` = fenêtre ignorée (celle qu'on déplace), `private` =
    /// onglet glissé (il ne rejoint qu'une fenêtre du même genre).
    fn tabs_under_cursor(&self, src: u32, skip: isize, private: bool) -> Option<(u32, f64, f64)> {
        let mut p = POINT::default();
        unsafe { GetCursorPos(&mut p) }.ok()?;
        let top = top_window_at(p, skip)?;
        let (wid, win, ui_h, side_w, priv_w) = std::iter::once((self.wid, &self.window, self.ui_h, self.side_w, self.private_win))
            .chain(self.others.iter().map(|w| (w.wid, &w.window, w.ui_h, w.side_w, w.private_win)))
            .find(|w| w.1.hwnd() == top)?;
        if wid == src || priv_w != private {
            return None;
        }
        let k = self.ui_scale() * win.scale_factor();
        let mut o = POINT::default();
        let _ = unsafe { ClientToScreen(HWND(top as _), &mut o) };
        let (x, y) = ((p.x - o.x) as f64 / k, (p.y - o.y) as f64 / k);
        // la barre d'onglets : l'en-tête, ou la colonne de gauche en onglets verticaux
        let over = y >= 0.0 && (y <= ui_h || (self.cfg["tabs"] == "v" && x >= 0.0 && x <= side_w));
        over.then_some((wid, x, y))
    }

    /// Montre dans la fenêtre visée l'endroit où l'onglet glissé arriverait (ou le retire).
    fn tab_over(&mut self, target: Option<(u32, f64, f64)>) {
        let prev = std::mem::replace(&mut self.tab_over, target.map(|t| t.0));
        if let Some(p) = prev.filter(|p| Some(*p) != self.tab_over) {
            self.js_win(p, "tabOver()");
        }
        if let Some((w, x, y)) = target {
            self.js_win(w, &format!("tabOver({x:.0},{y:.0})"));
        }
    }

    /// Onglet lâché sur la barre d'onglets d'une autre fenêtre : il la rejoint sans recharger sa page, à l'endroit
    /// visé (placé par l'interface d'arrivée). La fenêtre de départ se ferme si elle n'a plus d'onglet.
    fn tab_join(&mut self, id: u32, to: u32, x: f64, y: f64) -> bool {
        let Some(i) = self.idx(id) else { return false };
        if to == self.wid || self.others.iter().find(|w| w.wid == to).is_none_or(|w| w.private_win != self.tabs[i].private) {
            return false;
        }
        self.unsplit_from(id);
        let t = self.tabs.remove(i);
        if let Some(v) = &t.view {
            let _ = v.set_visible(false);
        }
        if self.tabs.is_empty() {
            if !self.show_stash() {
                self.close_window();
            }
        } else {
            let a = if i < self.active { self.active - 1 } else { self.active.min(self.tabs.len() - 1) };
            self.active = usize::MAX;
            self.activate(a);
        }
        if !self.focus_win(to) {
            return false; // impossible : la fenêtre visée vient d'être vérifiée
        }
        if let Some(v) = &t.view {
            let _ = v.reparent(self.window.hwnd());
        }
        self.tabs.push(t);
        self.activate(self.tabs.len() - 1);
        self.js(&format!("tabDropped({id},{x:.0},{y:.0})"));
        self.window.set_focus();
        true
    }

    fn idx(&self, id: u32) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    fn blank(&self) -> bool {
        self.tabs.get(self.active).is_none_or(|t| t.url.is_empty())
    }

    fn to_url(&self, s: &str) -> String {
        to_url(s, &self.search_template())
    }

    /// Modèle d'adresse du moteur choisi (search.rs) ; le moteur Plume suit le thème et l'accent de l'interface.
    fn search_template(&self) -> String {
        let dark = match theme_of(&self.cfg) {
            "light" => false,
            "dark" => true,
            _ => plume_ui::look::windows_dark(),
        };
        let own = self.cfg["accent"].as_str().unwrap_or("#0a84ff");
        let hub = hub_look()["accent"].as_str().unwrap_or("").to_string();
        let accent = if own == "#0a84ff" && !hub.is_empty() { hub } else { own.to_string() };
        search::template(&self.cfg, dark, &accent)
    }

    /// Zone de la page : sous l'en-tête, à droite des onglets verticaux, au-dessus des DevTools.
    fn content_rect(&self) -> Rect {
        let s = self.window.inner_size();
        let k = self.ui_scale() * self.scale();
        let top = (self.top_h() * k) as u32;
        let (fs, zen) = (self.x.page_fs, self.x.zen);
        let left = if fs || zen { 0 } else { (self.side_w * k) as u32 };
        let bottom = if fs { 0 } else { (self.dev.height() * k) as u32 };
        let right = if fs { 0 } else { (self.side_r * k) as u32 };
        Rect {
            position: PhysicalPosition::new(left as i32, top as i32).into(),
            size: PhysicalSize::new(s.width.saturating_sub(left + right), s.height.saturating_sub(top + bottom)).into(),
        }
    }

    /// L'UI recouvre toute la fenêtre quand un panneau est ouvert, sur un onglet vide,
    /// avec les onglets verticaux ou les DevTools ; sinon seulement la bande du haut.
    fn relayout(&mut self) {
        if self.window.is_minimized() {
            if let Some(v) = self.active_view() {
                let _ = v.set_visible(false);
            }
            return;
        }
        let max = self.window.is_maximized();
        if max != self.was_max {
            self.was_max = max;
            self.push();
        }
        let hide = self.blank();
        let full = !self.x.page_fs
            && (self.overlay
                || !self.x.tip.is_empty()
                || self.blank()
                || self.side_w > 0.0
                || self.dev.height() > 0.0
                || self.side_r > 0.0
                || self.x.split.is_some());
        let s = self.window.inner_size();
        let h = if full { s.height } else { (self.top_h() * self.ui_scale() * self.scale()) as u32 };
        let _ = self.ui.set_bounds(Rect { position: PhysicalPosition::new(0, 0).into(), size: PhysicalSize::new(s.width, h).into() });
        let r = self.content_rect();
        match self.x.split {
            Some(sp) if !hide => {
                let (ra, rb) = self.split_rects(r, sp);
                for (id, rr) in [(sp.a, ra), (sp.b, rb)] {
                    if let Some(v) = self.idx(id).and_then(|i| self.tabs[i].view.as_ref()) {
                        let _ = v.set_bounds(rr);
                        let _ = v.set_visible(true);
                    }
                }
            }
            _ => {
                if let Some(v) = self.active_view() {
                    let _ = v.set_bounds(r);
                    let _ = v.set_visible(!hide);
                }
            }
        }
        if let Some(p) = &self.x.peek {
            let _ = p.set_bounds(self.peek_rect());
        }
        // panneau latéral d'extension : à droite, sous son en-tête (caché quand un menu est ouvert)
        if let Some(p) = &self.sidep {
            let k = self.ui_scale() * self.scale();
            let (w, top) = ((self.side_r * k) as u32, ((self.ui_h + 38.0) * k) as u32);
            let _ = p.set_bounds(Rect {
                position: PhysicalPosition::new(s.width.saturating_sub(w) as i32, top as i32).into(),
                size: PhysicalSize::new(w, s.height.saturating_sub(top)).into(),
            });
            let _ = p.set_visible(!(self.overlay && self.ovr_full));
        }
        self.apply_ui_region();
    }

    /// Menus sans clignotement : l'interface passe au-dessus de la page mais n'est visible
    /// (et cliquable) que sur la barre du haut et la forme exacte du menu ouvert.
    fn apply_ui_region(&self) {
        unsafe {
            let mut host = HWND::default();
            if self.ui.controller().ParentWindow(&mut host).is_err() || host.is_invalid() {
                return;
            }
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
            // un message (toast) seul : visible par-dessus la page, sans rien changer d'autre
            let tip = !self.overlay && !self.x.tip.is_empty() && !self.blank() && !self.x.page_fs;
            if !self.overlay && !tip {
                let _ = SetWindowRgn(host, None, true);
                let _ = SetWindowPos(host, Some(HWND_BOTTOM), 0, 0, 0, 0, flags);
                return;
            }
            if !tip && (self.ovr_full || self.blank()) {
                let _ = SetWindowRgn(host, None, true);
            } else {
                let k = self.ui_scale() * self.scale();
                let s = self.window.inner_size();
                let px = |v: f64| (v * k).round() as i32;
                let rgn = CreateRectRgn(0, 0, s.width as i32, px(if tip { self.top_h() } else { self.ui_h }));
                let add = |r: HRGN| {
                    let _ = CombineRgn(Some(rgn), Some(rgn), Some(r), RGN_OR);
                    let _ = DeleteObject(r.into());
                };
                if self.side_w > 0.0 && !(tip && self.x.zen) {
                    add(CreateRectRgn(0, 0, px(self.side_w), s.height as i32));
                }
                for r in if tip { &self.x.tip } else { &self.ovr_rects } {
                    let (x, y, w, h) = (px(r[0]), px(r[1]), px(r[2]), px(r[3]));
                    add(CreateRoundRectRgn(x, y, x + w + 1, y + h + 1, px(28.0), px(28.0)));
                }
                let _ = SetWindowRgn(host, Some(rgn), true); // Windows garde la région
            }
            let _ = SetWindowPos(host, Some(HWND_TOP), 0, 0, 0, 0, flags);
        }
    }

    /// Page d'extension (fenêtre « popup » flottante ou panneau latéral).
    fn ext_view(&mut self, url: &str, rect: Rect, popup: bool) -> Option<WebView> {
        let (wid, p1, p2, p3, p4) = (self.wid, self.proxy.clone(), self.proxy.clone(), self.proxy.clone(), self.proxy.clone());
        let v = WebViewBuilder::new()
            .with_environment(self.env.clone())
            .with_url(url)
            .with_bounds(rect)
            .with_devtools(true)
            .with_new_window_req_handler(move |u, f| {
                if is_popup(&f) {
                    return NewWindowResponse::Allow; // vraie fenêtre (connexion, approbation…)
                }
                let _ = p1.send_event(Ev::Open(wid, u, guard::Src::Page));
                NewWindowResponse::Deny
            })
            .with_initialization_script(SIDE_PANEL_JS)
            .with_ipc_handler(move |r| {
                let body: Value = serde_json::from_str(r.body()).unwrap_or_default();
                if body["c"] == "side-open" {
                    let m = json!({"c": "side-open", "uri": r.uri().to_string(), "page": body["page"]});
                    let _ = p4.send_event(Ev::Ui(wid, m.to_string()));
                }
            })
            .with_on_page_load_handler(move |e, _| {
                if popup && matches!(e, PageLoadEvent::Finished) {
                    let _ = p2.send_event(Ev::Ui(wid, r#"{"c":"popup-measure"}"#.into()));
                }
            })
            .build_as_child(&self.window)
            .ok()?;
        clip_siblings(&v);
        unsafe {
            let mut tok = 0i64;
            let core = v.webview();
            // window.close() dans l'extension → on ferme
            let pc = p3.clone();
            let msg = if popup { r#"{"c":"popup-close"}"# } else { r#"{"c":"side-close"}"# };
            let _ = core.add_WindowCloseRequested(
                &WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
                    let _ = pc.send_event(Ev::Ui(wid, msg.into()));
                    Ok(())
                })),
                &mut tok,
            );
            if popup {
                // clic ailleurs → la popup se ferme (comme Chrome)
                let _ = v.controller().add_LostFocus(
                    &FocusChangedEventHandler::create(Box::new(move |_, _| {
                        let _ = p3.send_event(Ev::Ui(wid, r#"{"c":"popup-close","lost":true}"#.into()));
                        Ok(())
                    })),
                    &mut tok,
                );
            }
        }
        let _ = v.focus();
        Some(v)
    }

    fn open_ext_popup(&mut self, url: &str, anchor_right: f64) {
        self.popup = None;
        let k = self.ui_scale() * self.scale();
        let s = self.window.inner_size();
        let (w, h) = ((360.0 * k) as u32, (520.0 * k) as u32);
        let right = ((anchor_right + 4.0) * k).min(s.width as f64) as i32;
        let x = (right - w as i32).max(4);
        let y = ((self.ui_h - 4.0) * k) as i32;
        let rect = Rect { position: PhysicalPosition::new(x, y).into(), size: PhysicalSize::new(w, h).into() };
        self.popup = self.ext_view(url, rect, true);
        self.popup_anchor = anchor_right;
        self.popup_at = Instant::now();
    }

    fn open_side_panel(&mut self, url: &str, ext: Value) {
        self.popup = None;
        self.side_r = 380.0;
        let rect = Rect { position: PhysicalPosition::new(0, 0).into(), size: PhysicalSize::new(10u32, 10u32).into() };
        self.sidep = self.ext_view(url, rect, false);
        self.sidep_ext = ext;
        self.relayout();
        self.push();
    }

    fn close_side_panel(&mut self) {
        self.sidep = None;
        self.sidep_ext = Value::Null;
        self.side_r = 0.0;
        self.relayout();
        self.push();
    }

    /// Everything the pages may have to know, every site together: never given as it is (guard::page_cfg_code, guard::page_cfg_for).
    fn page_cfg_all(&self) -> Value {
        let c = &self.cfg;
        // préchargement (#4) : coupé sur batterie ou connexion limitée si demandé
        let pf = if c["prefetch"] == true && !(c["prefetchSave"] == true && (self.batt || self.metered)) { c["prefetchMode"].clone() } else { json!("off") };
        let lite_auto: Vec<String> = match adblock::LITE.read().ok().and_then(|l| l.clone()) {
            Some((d, m)) => {
                let mut v: Vec<String> = m.iter().filter(|(_, f)| *f & adblock::LITE_AUTO != 0).map(|(h, _)| h.clone()).collect();
                if d & adblock::LITE_AUTO != 0 {
                    v.push("*".into());
                    v.extend(m.iter().filter(|(_, f)| *f & adblock::LITE_AUTO == 0).map(|(h, _)| format!("-{h}")));
                }
                v
            }
            None => vec![],
        };
        let (cc, ccjs) = self.cc_page_cfg();
        json!({"ab": c["ab"], "allow": c["allow"], "tint": c["adaptive"] == true, "cc": cc, "ccjs": ccjs, "dark": c["dark"], "light": c["light"], "darkAll": c["darkAll"],
            "pf": pf, "pfd": c["prefetchDelay"], "pwo": c["pwgen"] == true && c["pwOffer"] == true, "form": c["sleepWl"] == true && c["sleepForms"] == true,
            "call": c["sleepWl"] == true && c["sleepCalls"] == true, "noAuto": lite_auto,
            "peek": if c["peek"] == true { c["peekTrigger"].clone() } else { json!("") }, "peekSites": c["peekSites"],
            "gest": if c["gestures"] == true { json!({"trail": c["gestTrail"], "sens": c["gestSens"]}) } else { Value::Null },
            "navSide": c["navBtns"] == true && c["navSide"] == true})
    }

    /// Lu au tout début de chaque document, avant tout script de la page : il ne donne que ce qui concerne le site de
    /// ce document (aucune page ne voit les listes de sites de la personne).
    fn cfg_script(&self) -> String {
        guard::page_cfg_code(&self.page_cfg_all())
    }

    /// La configuration d'une page déjà ouverte : seulement ce qui concerne son propre site (voir guard::page_cfg_for).
    fn page_cfg_js(&self, url: &str) -> String {
        let host = url.split_once("://").map_or("", |(_, r)| r).split(['/', '?', '#']).next().unwrap_or("");
        let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
        format!("window.__plume&&window.__plume.apply({})", guard::page_cfg_for(&self.page_cfg_all(), host))
    }

    fn build_view(&mut self, i: usize) {
        let id = self.tabs[i].id;
        let private = self.tabs[i].private;
        let url = self.tabs[i].url.clone();
        // article enregistré (#38) : servi depuis le disque par un nom d'hôte virtuel, posé avant la navigation
        let rl = url.starts_with("https://reading.plume/");
        let cont = if private { 0 } else { self.tabs[i].cont };
        let (p1, p2, p3, p4) = (self.proxy.clone(), self.proxy.clone(), self.proxy.clone(), self.proxy.clone());
        let mut b = WebViewBuilder::new().with_environment(self.env.clone()).with_incognito(private);
        if cont > 0 {
            b = b.with_profile_name(format!("plume-c{cont}")); // conteneur : cookies et stockage à part (#19)
        }
        // vue pour window.open : WebView2 exige une vue jamais chargée, la page d'origine la remplit ; les autres
        // vues chargent leur adresse une fois leur script de configuration posé (plus bas)
        let blank = std::mem::take(&mut self.adopt_blank);
        let built = b
            .with_back_forward_navigation_gestures(self.cfg["navBtns"] == true && self.cfg["navSwipe"] == true)
            .with_bounds(self.content_rect())
            .with_visible(false)
            .with_devtools(true)
            .with_initialization_script_for_main_only(page_js(), true)
            .with_document_title_changed_handler(move |t| {
                let _ = p1.send_event(Ev::Title(id, t));
            })
            .with_on_page_load_handler(move |e, _| {
                let _ = p2.send_event(Ev::Loading(id, matches!(e, PageLoadEvent::Started)));
            })
            // Comme Chrome : fenêtre ouverte par un script sans clic → bloquée (compteur du bouclier) ;
            // window.open avec une taille (connexion Google/Microsoft/Discord, paiement…) → fenêtre popup de Plume,
            // un simple lien → onglet. Dans les deux cas la vue devient la fenêtre de window.open (window.opener,
            // postMessage, window.close). Jamais l'onglet lui-même.
            .with_new_window_req_handler(move |u, f| {
                // garde : l'onglet ne suit pas la fenêtre par script (popups::steer, dans hook_tab)
                popups::note(id, &u, private, f.user_initiated);
                if !f.user_initiated {
                    let _ = p3.send_event(Ev::Blocked(id, popups::host(&u)));
                    return NewWindowResponse::Deny;
                }
                // ce fil (créé par wry) attend la vue que la boucle de Plume crée
                let popup = is_popup(&f).then(|| (f.size.map(|s| (s.width, s.height)), f.position.map(|p| (p.x, p.y))));
                let (tx, rx) = std::sync::mpsc::channel();
                let _ = p3.send_event(Ev::NewWin(NewWin { opener: id, url: u, private, popup, tx }));
                match rx.recv_timeout(Duration::from_secs(10)) {
                    Ok(Some(c)) => NewWindowResponse::Create { webview: c.0 },
                    _ => NewWindowResponse::Deny,
                }
            })
            .with_ipc_handler(move |r| {
                let _ = p4.send_event(Ev::Page(id, r.uri().to_string(), r.body().clone()));
            })
            .build_as_child(&self.window);
        #[cfg(feature = "test-hook")]
        let built = engine::refuse(built);
        self.tabs[i].dead = false;
        let v = match built {
            Ok(v) => v,
            Err(e) => return self.no_view(i, &e),
        };
        self.has_view(i);
        clip_siblings(&v);
        unsafe {
            let _ = hook_tab(&v, id, self.wid, private, &self.proxy);
            App::hook_audio(&v, id, &self.proxy);
            search::hook_menu(&v, id, &self.proxy);
            if rl && let Ok(w3) = v.webview().cast::<ICoreWebView2_3>() {
                let _ = w3.SetVirtualHostNameToFolderMapping(
                    w!("reading.plume"),
                    &HSTRING::from(App::rl_dir().as_path()),
                    COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_DENY_CORS,
                );
            }
            if rl {
                tools07::hook_reading(&v);
            }
        }
        zoom::watch(&v, id, &self.proxy);
        if cont > 0 {
            self.cont_exts(cont, &v);
        }
        // la configuration avant le premier document (page.js la prend quand ce script l'appelle)
        self.tabs[i].cfg_js = add_doc_script(&v.webview(), &self.cfg_script()).unwrap_or_default();
        if !blank && v.load_url(&url).is_ok() {
            self.tabs[i].way = Some(0);
        }
        self.tabs[i].view = Some(v);
        self.zoom_apply(id);
    }

    /// Onglet protégé de la veille (#3) : site en liste blanche, formulaire en cours, appel en cours.
    fn protected(&self, t: &Tab) -> bool {
        let c = &self.cfg;
        c["sleepWl"] == true
            && (strs(&c["sleepList"]).iter().any(|h| *h == import::host_of(&t.url))
                || (c["sleepForms"] == true && t.dirty)
                || (c["sleepCalls"] == true && t.call))
    }

    /// Its page may be unloaded: nothing in it would be lost, and Plume can load it again.
    fn may_unload(&self, t: &Tab) -> bool {
        let sound = self.cfg["sleepWl"] != true || self.cfg["sleepAudio"] != false;
        !t.private && !t.heard(sound) && !self.protected(t) && !self.dl_running(t.id)
    }

    /// Téléchargement en cours lancé depuis cet onglet : sa page doit rester ouverte, sinon on ne le suit plus.
    fn dl_running(&self, tab: u32) -> bool {
        self.downloads.iter().any(|d| d["tab"].as_u64() == Some(tab as u64) && d["state"] == "run")
    }

    fn dl_count(&self) -> usize {
        self.downloads.iter().filter(|d| d["state"] == "run").count()
    }

    /// Page d'un onglet qui disparaît : libérée tout de suite (processus de rendu), sauf si un téléchargement
    /// en cours en dépend : elle reste alors cachée et muette jusqu'à la fin, sinon on ne le suivrait plus.
    fn release_view(&mut self, id: u32, v: Option<WebView>) {
        match v {
            Some(v) if self.dl_running(id) => {
                let _ = v.set_visible(false);
                unsafe {
                    if let Ok(c8) = v.webview().cast::<ICoreWebView2_8>() {
                        let _ = c8.SetIsMuted(true);
                    }
                }
                self.dl_keep.push((self.wid, id, v));
            }
            v => drop(v),
        }
    }

    /// Ferme les onglets choisis de la fenêtre (« Rouvrir l'onglet fermé » les retrouve), en passant leurs pages par
    /// release_view.
    fn drop_tabs(&mut self, gone: impl Fn(&Tab) -> bool) {
        let mut i = 0;
        while i < self.tabs.len() {
            if gone(&self.tabs[i]) {
                self.unsplit_from(self.tabs[i].id);
                let t = self.tabs.remove(i);
                self.clear_if_last(&t);
                self.keep_closed(t.to_reopen());
                self.release_view(t.id, t.view);
            } else {
                i += 1;
            }
        }
    }

    /// Fermeture de Plume pendant un téléchargement : Oui ferme quand même.
    fn confirm_quit(&self) -> bool {
        let n = self.dl_count();
        let msg = if n == 1 {
            i18n::tr("A download is in progress. It will stop if you close Plume.\n\nClose Plume anyway?").to_string()
        } else {
            i18n::trf("{n} downloads are in progress. They will stop if you close Plume.\n\nClose Plume anyway?", &[("n", &n.to_string())])
        };
        unsafe { MessageBoxW(Some(HWND(self.window.hwnd() as _)), &HSTRING::from(msg), w!("Plume"), MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) == IDYES }
    }

    /// Onglet en arrière-plan : caché + suspendu (scripts et rendu arrêtés) + mémoire minimale.
    fn sleep(&mut self, i: usize) {
        self.tabs[i].left();
        self.suspend(i);
    }

    /// The page of a tab that is not on screen. One still on its way is only hidden: suspended, it would stay as it is,
    /// without its title, until the tab is chosen (it comes back here once loaded, Ev::Way).
    fn suspend(&mut self, i: usize) {
        let keep = self.protected(&self.tabs[i]) || self.tabs[i].pip || self.dl_running(self.tabs[i].id) || self.tabs[i].way.is_some();
        if let Some(v) = &self.tabs[i].view {
            let _ = v.set_visible(false);
            if keep {
                return; // liste blanche : caché mais jamais suspendu
            }
            let _ = v.set_memory_usage_level(MemoryUsageLevel::Low);
            unsafe {
                if let Ok(c3) = v.webview().cast::<ICoreWebView2_3>() {
                    let _ = c3.TrySuspend(&TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(()))));
                }
            }
        }
    }

    fn loaded_behind(&mut self, id: u32) {
        if self.focus_tab(id)
            && let Some(i) = self.idx(id).filter(|i| !self.on_screen(*i))
        {
            self.suspend(i);
        }
    }

    fn activate(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        self.popup = None;
        if i != self.active {
            self.leave_page_fs();
        }
        let id_i = self.tabs[i].id;
        if let Some(sp) = self.x.split.filter(|sp| sp.a != id_i && sp.b != id_i) {
            let _ = sp;
            self.unsplit();
        }
        let in_split = self.x.split.is_some();
        // (the other half of a split screen stays on screen, with its video)
        if i != self.active && self.active < self.tabs.len() && !in_split {
            self.auto_pip(self.active); // la vidéo continue en PiP (#32)
            self.sleep(self.active);
        }
        self.active = i;
        self.pip_back(i);
        if self.tabs[i].auto_muted {
            self.set_mute(i, false);
        }
        self.overlay = false;
        let page = internal(&self.tabs[i].url);
        if self.tabs[i].view.is_none() && !self.tabs[i].url.is_empty() && !page {
            self.build_view(i);
        } else if self.tabs[i].dead {
            self.revive(i);
        }
        self.save_soon();
        let t = &mut self.tabs[i];
        t.last = Instant::now();
        t.lv = now_ms();
        if let Some(v) = &t.view {
            let _ = v.set_memory_usage_level(MemoryUsageLevel::Normal);
        }
        self.relayout();
        if let Some(v) = &self.tabs[i].view {
            let _ = v.focus();
        } else if self.ui_ready {
            let _ = self.ui.focus();
            if !page {
                self.js("focusBar()"); // page plume:// : son panneau garde la main, pas la barre d'adresse
            }
        }
        let title = self.tabs[i].title.clone();
        self.window.set_title(if title.is_empty() { "Plume" } else { &title });
        self.dev_retarget();
        self.push();
        self.push_lists();
    }

    /// Requête, fenêtre ou redirection bloquée dans un onglet : compteur du bouclier et liste par domaine.
    fn count_blocked(&mut self, id: u32, h: String) {
        let Some(t) = self.tab_mut(id) else { return };
        t.blocked += 1;
        match t.bl.iter().position(|x| x.0 == h) {
            Some(k) => t.bl[k].1 += 1,
            None if t.bl.len() < 300 => t.bl.push((h, 1)),
            None => {}
        }
        let n = t.blocked;
        self.stat_add("b", 1.0);
        if self.tabs.get(self.active).is_some_and(|t| t.id == id) {
            self.js(&format!("blk({n})"));
        }
    }

    /// window.open / target=_blank après un clic (Ev::NewWin) : crée la vue, vide, qui accueille la nouvelle page.
    fn new_win(&mut self, target: &EventLoopWindowTarget<Ev>, r: NewWin) {
        let mut core = None;
        if self.focus_tab(r.opener) {
            let (oc, page) = self.idx(r.opener).map_or((0, String::new()), |k| (self.tabs[k].cont, import::host_of(&self.tabs[k].url)));
            let oc = if r.private { 0 } else { oc };
            // fenêtre vers un domaine de pub connu : bloquée comme ses requêtes (sauf site où le bloqueur est coupé)
            let h = popups::host(&r.url);
            if adblock::listed(&h) && !adblock::allowed(&page) {
                self.count_blocked(r.opener, h);
            } else if let Some((size, pos)) = r.popup {
                core = self.popup_window(target, size, pos, oc, r.private);
            } else {
                // même profil que la page d'origine (exigé par WebView2), donc même conteneur
                self.open_cont = Some(oc);
                self.next_opener = r.opener;
                self.adopt_blank = true;
                self.new_tab(Some(r.url.clone()), true, r.private);
                self.adopt_blank = false;
                // rien n'est chargé : la page qui l'a ouverte peut encore écrire dans son document vide ou arrêter
                // la navigation ; la barre montre about:blank jusqu'au premier document affiché
                if let Some(t) = self.tabs.get_mut(self.active) {
                    t.committed = false;
                }
                core = self.tabs.get(self.active).and_then(|t| t.view.as_ref()).map(|v| v.webview());
            }
        }
        let tab = self.tabs.get(self.active).map(|t| t.id);
        // la page n'attend plus (délai dépassé) : l'onglet vide charge l'adresse lui-même
        if r.tx.send(core.clone().map(SendCore)).is_err()
            && r.popup.is_none()
            && core.is_some()
            && let Some(v) = tab.and_then(|t| self.idx(t)).and_then(|i| self.tabs[i].view.as_ref())
        {
            let _ = v.load_url(&r.url);
        }
    }

    /// Fenêtre popup demandée avec une taille (connexion Google/Microsoft/Discord, paiement…) : vraie fenêtre
    /// Windows avec sa vue, même profil que la page d'origine ; window.close() la ferme. Une ligne d'adresse en
    /// lecture seule (dessinée par Windows, hors de la page) montre l'origine du document affiché ; la fenêtre reste
    /// entière sur l'écran, et la page a les mêmes protections qu'un onglet (bloqueur, téléchargements, focus).
    fn popup_window(
        &mut self,
        target: &EventLoopWindowTarget<Ev>,
        size: Option<(f64, f64)>,
        pos: Option<(f64, f64)>,
        cont: u32,
        private: bool,
    ) -> Option<ICoreWebView2> {
        let (w, h) = size.unwrap_or((500.0, 600.0));
        let (w, h) = (w.clamp(200.0, 1600.0), h.clamp(200.0, 1200.0));
        let win = WindowBuilder::new()
            .with_title("Plume")
            .with_window_icon(Icon::from_resource(1, None).ok())
            .with_inner_size(tao::dpi::LogicalSize::new(w, h + POPUP_STRIP))
            .with_visible(false)
            .build(target)
            .ok()?;
        // position demandée par la page (px CSS de l'écran), sinon au milieu de la fenêtre de Plume ; toujours
        // ramenée dans la zone de travail de l'écran le plus proche
        let k = self.scale();
        let o = win.outer_size();
        let (ow, oh) = (o.width as i32, o.height as i32);
        let at = match pos {
            Some((x, y)) => ((x * k) as i32, (y * k) as i32),
            None => {
                let m = self.window.outer_position().unwrap_or_default();
                let ms = self.window.outer_size();
                (m.x + (ms.width as i32 - ow) / 2, m.y + (ms.height as i32 - oh) / 3)
            }
        };
        let mut at = at;
        // deux passes : arrivée sur un écran d'une autre échelle, Windows redimensionne la fenêtre ; on la remet entière
        for _ in 0..2 {
            let o = win.outer_size();
            let (ow, oh) = (o.width as i32, o.height as i32);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            let hm = unsafe { MonitorFromPoint(POINT { x: at.0 + ow / 2, y: at.1 + oh / 2 }, MONITOR_DEFAULTTONEAREST) };
            if unsafe { GetMonitorInfoW(hm, &mut mi) }.as_bool() {
                let r = mi.rcWork;
                let (x, y, cw, ch) = guard::clamp_rect(at.0, at.1, ow, oh, (r.left, r.top, r.right, r.bottom));
                if cw < ow || ch < oh {
                    let i = win.inner_size();
                    win.set_inner_size(PhysicalSize::new(i.width.saturating_sub((ow - cw) as u32), i.height.saturating_sub((oh - ch) as u32)));
                }
                win.set_outer_position(PhysicalPosition::new(x, y));
                at = win.outer_position().map(|p| (p.x, p.y)).unwrap_or((x, y));
            }
        }
        let wid = win.id();
        let id = self.next(); // identifiant à part (jamais celui d'un onglet) pour les protections des onglets
        let (p1, p2, p3, p4) = (self.proxy.clone(), self.proxy.clone(), self.proxy.clone(), self.proxy.clone());
        let mut b = WebViewBuilder::new().with_environment(self.env.clone()).with_incognito(private);
        if cont > 0 {
            b = b.with_profile_name(format!("plume-c{cont}"));
        }
        let (ui, p5) = (self.wid, self.proxy.clone());
        let v = b
            .with_bounds(Rect { position: PhysicalPosition::new(0, 0).into(), size: win.inner_size().into() })
            .with_devtools(true)
            .with_document_title_changed_handler(move |t| {
                let _ = p1.send_event(Ev::PopTitle(wid, t));
            })
            // depuis la popup : lien ou fenêtre au clic → onglet de Plume (http et https seulement), script sans clic → bloqué
            .with_new_window_req_handler(move |u, f| {
                if f.user_initiated {
                    let _ = p2.send_event(Ev::Open(ui, u, guard::Src::Page));
                }
                NewWindowResponse::Deny
            })
            .build_as_child(&win)
            .ok()?;
        clip_siblings(&v);
        let core = v.webview();
        let edit = popup_strip(&win);
        unsafe {
            let _ = hook_tab(&v, id, self.wid, private, &self.proxy);
            let mut tok = 0i64;
            let _ = core.add_WindowCloseRequested(
                &WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
                    let _ = p3.send_event(Ev::PopClose(wid));
                    Ok(())
                })),
                &mut tok,
            );
            let _ = core.add_SourceChanged(
                &SourceChangedEventHandler::create(Box::new(move |s, _| {
                    if let Some(s) = s {
                        let mut u = PWSTR::null();
                        s.Source(&mut u)?;
                        let u = webview2_com::take_pwstr(u);
                        if !private {
                            let seen = u.clone();
                            let _ = p5.send_event(Ev::Do(Box::new(move |app: &mut App| app.note_visit(cont, &seen))));
                        }
                        let _ = p4.send_event(Ev::PopUrl(wid, u));
                    }
                    Ok(())
                })),
                &mut tok,
            );
        }
        popup_address(edit, "about:blank");
        popup_layout(&win, &v, edit);
        win.set_visible(true);
        let _ = v.focus();
        self.popwins.push((win, v, edit));
        Some(core)
    }

    fn new_tab(&mut self, url: Option<String>, fg: bool, private: bool) {
        // une fenêtre InPrivate n'a que des onglets InPrivate, quel que soit le chemin qui ouvre l'onglet (rouvrir un
        // onglet fermé, « ouvrir en onglet » d'un coup d'œil, archive, lire plus tard…). Sauf la page d'une extension
        // (options, panneau ouvert en onglet) : les extensions vivent dans le profil normal, pas dans le profil InPrivate,
        // et l'historique ne garde que les pages http(s).
        let ext_page = url.as_deref().is_some_and(|u| u.starts_with("chrome-extension://"));
        let private = private || (self.private_win && !ext_page);
        let id = self.next();
        // jamais au milieu des onglets épinglés
        let pins = self.tabs.iter().filter(|t| t.pinned).count();
        let from = if fg { 0 } else { self.tabs.get(self.active).map_or(0, |a| a.id) };
        let mut pos = if self.tabs.is_empty() { 0 } else { (self.active + 1).max(pins) };
        // several links opened behind, one after the other, stay in that order
        while from > 0 && self.tabs.get(pos).is_some_and(|t| t.from == from) {
            pos += 1;
        }
        let mut t = Tab::new(id, url.clone().unwrap_or_default(), String::new(), String::new());
        t.from = from;
        t.private = private;
        t.opener = std::mem::take(&mut self.next_opener);
        // InPrivate : jamais de conteneur, et le conteneur demandé pour cet onglet ne passe pas au suivant
        t.cont = if private {
            self.open_cont = None;
            0
        } else {
            self.cont_for(url.as_deref())
        };
        // un onglet ouvert depuis un groupe reste dans le groupe
        let page = url.as_deref().is_some_and(internal);
        t.group = self.tabs.get(self.active).map_or(0, |a| if url.is_some() && !page { a.group } else { 0 });
        self.tabs.insert(pos, t);
        if !fg && url.is_some() && !page {
            self.build_view(pos);
            self.bg_mute(pos);
            self.sleep(pos);
        }
        if fg || self.tabs.len() == 1 {
            self.activate(pos);
        } else {
            self.push();
        }
    }

    fn close_tab(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        self.unsplit_from(self.tabs[i].id);
        let t = self.tabs.remove(i);
        self.clear_if_last(&t);
        self.keep_closed(t.to_reopen());
        self.save_soon();
        if self.dev.target == t.id {
            self.dev_close();
        }
        self.release_view(t.id, t.view);
        self.gc_groups();
        if self.tabs.is_empty() {
            // the last tab of its space: another space of the window takes its place, with its tabs
            if self.show_stash() {
            } else if !self.others.is_empty() {
                self.close_window();
            } else {
                let p = self.private_win;
                self.new_tab(None, true, p);
            }
            return;
        }
        if i < self.active || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        let a = self.active;
        self.active = usize::MAX;
        self.activate(a);
    }

    fn go(&mut self, text: &str) {
        let url = self.to_url(text);
        if url.is_empty() {
            return;
        }
        let i = self.active;
        popups::forget(self.tabs[i].id); // l'utilisateur va ailleurs lui-même : pas de garde anti-détournement
        // site toujours ouvert dans un conteneur (#19)
        if let Some(c) = self.cont_site(&url).filter(|c| *c != self.tabs[i].cont && !self.tabs[i].private) {
            if self.tabs[i].view.is_some() {
                self.open_cont = Some(c);
                return self.new_tab(Some(url), true, false);
            }
            self.tabs[i].cont = c;
        }
        self.overlay = false;
        self.tabs[i].url = url.clone();
        match &self.tabs[i].view {
            Some(v) => {
                let _ = v.load_url(&url);
            }
            None => self.build_view(i),
        }
        self.relayout();
        if let Some(v) = &self.tabs[i].view {
            let _ = v.set_memory_usage_level(MemoryUsageLevel::Normal);
            let _ = v.focus();
        }
        self.dev_retarget();
        self.push();
    }

    /// Économiseur de mémoire : décharge les onglets inactifs depuis longtemps (sauf s'ils jouent du son).
    fn discard_idle(&mut self) {
        self.update_power();
        // sur batterie (#2), les onglets s'endorment plus vite
        let mins = if self.batt { self.cfg["battSleep"].as_u64().unwrap_or(2) } else { self.cfg["sleep"].as_u64().unwrap_or(10) };
        let mut changed = false;
        if mins > 0 {
            let limit = Duration::from_secs(mins * 60);
            let dev = self.dev.target;
            let audio_ok = self.cfg["sleepWl"] != true || self.cfg["sleepAudio"] != false;
            let mut freed = 0u64;
            // every window and space: what is on screen (or shown by the developer tools) stays
            let mut seen: Vec<u32> = self.tabs.get(self.active).map(|t| t.id).into_iter().chain([dev]).collect();
            seen.extend(self.x.split.into_iter().flat_map(|sp| [sp.a, sp.b]));
            for w in &self.others {
                seen.extend(w.tabs.get(w.active).map(|t| t.id).into_iter().chain([w.dev.target]));
                seen.extend(w.x.split.into_iter().flat_map(|sp| [sp.a, sp.b]));
            }
            let idle: Vec<u32> = self
                .every_tab()
                .filter(|t| t.view.is_some() && t.last.elapsed() >= limit && !t.private && !t.pip && !seen.contains(&t.id))
                .filter(|t| !self.protected(t) && !self.dl_running(t.id))
                .map(|t| t.id)
                .collect();
            for t in self.every_tab_mut().filter(|t| idle.contains(&t.id)) {
                let playing = audio_ok
                    && t.view.as_ref().is_some_and(|v| unsafe {
                        let mut b = BOOL(0);
                        v.webview().cast::<ICoreWebView2_8>().and_then(|c| c.IsDocumentPlayingAudio(&mut b)).is_ok() && b.as_bool()
                    });
                if !playing {
                    // mémoire libérée (#6) : la dernière mesure, sinon une estimation prudente
                    freed += if t.ram > 0 { t.ram } else { 60 << 20 };
                    t.view = None;
                    t.still();
                    changed = true;
                }
            }
            if freed > 0 {
                self.stat_add("f", (freed >> 20) as f64);
            }
        }
        // un mot de passe tapé n'attend « Enregistrer » que tant que la barre le propose
        let stale = |t: &Tab| t.pend_pw.is_some() && t.info.as_ref().is_none_or(|x| x["k"] != "save");
        for t in self.every_tab_mut().filter(|t| stale(t)) {
            t.forget_pw();
        }
        // verrouillage automatique du coffre
        let lock = self.cfg["autolock"].as_u64().unwrap_or(15);
        if lock > 0 && self.vault.unlocked() && self.pw_used.elapsed() > Duration::from_secs(lock * 60) {
            self.lock_vault();
            changed = true;
        }
        if changed {
            self.push();
        }
        if self.cfg["stats"] == true && self.cfg["statsHome"] == true {
            self.push_stats();
        }
        self.in_every_window(|app| app.auto_close());
        self.save();
    }

    /* ---------- Performance (0.7) ---------- */

    /// Relevé mémoire / CPU : seulement quand le badge des onglets ou le gestionnaire de tâches en a besoin.
    fn poller(&self) {
        let every = if self.tasks_open {
            2
        } else if self.cfg["ram"] == true {
            self.cfg["ramEvery"].as_u64().unwrap_or(5).clamp(1, 60) as u32
        } else {
            0
        };
        RAM_EVERY.store(every, Ordering::Relaxed);
        if every > 0 && !POLLER.swap(true, Ordering::Relaxed) {
            let p = self.proxy.clone();
            std::thread::spawn(move || {
                loop {
                    // d'abord attendre : WebView2 plante si on demande ses processus pendant son démarrage
                    std::thread::sleep(Duration::from_secs(RAM_EVERY.load(Ordering::Relaxed).max(2) as u64));
                    let n = RAM_EVERY.load(Ordering::Relaxed);
                    if n == 0 || p.send_event(Ev::RamTick).is_err() {
                        break;
                    }
                }
                POLLER.store(false, Ordering::Relaxed);
            });
        }
    }

    /// Processus WebView2 (navigateur, rendu, GPU…) avec les cadres qu'ils affichent.
    fn poll_procs(&self) {
        if !self.ui_ready {
            return;
        }
        let Ok(e13) = self.env.cast::<ICoreWebView2Environment13>() else { return };
        let p = self.proxy.clone();
        unsafe {
            let _ = e13.GetProcessExtendedInfos(&GetProcessExtendedInfosCompletedHandler::create(Box::new(move |r, list| {
                r?;
                let Some(list) = list else { return Ok(()) };
                let mut n = 0u32;
                list.Count(&mut n)?;
                let mut out = vec![];
                for i in 0..n {
                    let x = list.GetValueAtIndex(i)?;
                    let info = x.ProcessInfo()?;
                    let (mut pid, mut kind) = (0i32, COREWEBVIEW2_PROCESS_KIND::default());
                    info.ProcessId(&mut pid)?;
                    info.Kind(&mut kind)?;
                    let (mut frames, mut srcs) = (vec![], vec![]);
                    // seuls les processus de rendu ont des cadres (les autres font planter WebView2)
                    if kind == COREWEBVIEW2_PROCESS_KIND_RENDERER
                        && let Ok(coll) = x.AssociatedFrameInfos()
                    {
                        let it = coll.GetIterator()?;
                        let mut has = BOOL(0);
                        it.HasCurrent(&mut has)?;
                        while has.as_bool() {
                            let f = it.GetCurrent()?;
                            if let Ok(f2) = f.cast::<ICoreWebView2FrameInfo2>() {
                                let mut id = 0u32;
                                f2.FrameId(&mut id)?;
                                frames.push(id);
                            }
                            let mut src = PWSTR::null();
                            f.Source(&mut src)?;
                            srcs.push(webview2_com::take_pwstr(src));
                            it.MoveNext(&mut has)?;
                        }
                    }
                    out.push((pid as u32, kind.0, frames, srcs));
                }
                let _ = p.send_event(Ev::Procs(out));
                Ok(())
            })));
        }
    }

    fn on_procs(&mut self, list: Vec<(u32, i32, Vec<u32>, Vec<String>)>) {
        let ncpu = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64;
        let now = Instant::now();
        // cadre principal de chaque onglet (toutes les fenêtres) → onglet
        let mut by_frame: HashMap<u32, (u32, String)> = HashMap::new();
        for t in self.every_tab() {
            if let Some(fid) = t.view.as_ref().and_then(main_frame) {
                by_frame.insert(fid, (t.id, if t.title.is_empty() { t.url.clone() } else { t.title.clone() }));
            }
        }
        let mut per_tab: HashMap<u32, (u64, usize)> = HashMap::new();
        let mut procs = vec![];
        let mut seen = vec![];
        for (pid, kind, frames, srcs) in list {
            let (mem, cpu) = perf::stat(pid).unwrap_or((0, 0));
            let pct = match self.cpu_prev.get(&pid) {
                Some((c0, t0)) => {
                    let dt = now.duration_since(*t0).as_nanos() as f64 / 100.0;
                    if dt > 0.0 { (cpu.saturating_sub(*c0) as f64 / dt / ncpu * 100.0).min(100.0) } else { 0.0 }
                }
                None => 0.0,
            };
            self.cpu_prev.insert(pid, (cpu, now));
            seen.push(pid);
            let mut tabs: Vec<u32> = vec![];
            let mut titles: Vec<String> = vec![];
            for f in &frames {
                if let Some((id, title)) = by_frame.get(f).filter(|(id, _)| !tabs.contains(id)) {
                    tabs.push(*id);
                    titles.push(title.clone());
                }
            }
            let ui = srcs.iter().any(|s| s.starts_with("http://plume.ui") || s.starts_with("plume:"));
            let exts: Vec<Value> = srcs
                .iter()
                .filter_map(|s| s.strip_prefix("chrome-extension://").and_then(|r| r.split('/').next()))
                .map(|id| self.exts.iter().find(|e| e["id"] == id).map(|e| e["name"].clone()).unwrap_or(json!(id)))
                .collect();
            for id in &tabs {
                per_tab.insert(*id, (mem, tabs.len()));
            }
            // a page that no longer answers, stopped by the person (engine.rs)
            if self.engine.stop.is_some_and(|id| tabs.contains(&id)) {
                self.engine.stop = None;
                perf::kill(pid);
            }
            let kind = match COREWEBVIEW2_PROCESS_KIND(kind) {
                COREWEBVIEW2_PROCESS_KIND_BROWSER => "browser",
                COREWEBVIEW2_PROCESS_KIND_RENDERER => "renderer",
                COREWEBVIEW2_PROCESS_KIND_GPU => "gpu",
                COREWEBVIEW2_PROCESS_KIND_UTILITY => "utility",
                _ => "other",
            };
            procs
                .push(json!({"pid": pid, "kind": kind, "mem": mem, "cpu": (pct * 10.0).round() / 10.0, "tabs": tabs, "titles": titles, "ext": exts, "ui": ui}));
        }
        self.cpu_prev.retain(|p, _| seen.contains(p));
        for t in self.every_tab_mut() {
            t.ram = per_tab.get(&t.id).map_or(0, |x| x.0);
        }
        // Plume lui-même (l'hôte des WebView2)
        let me = std::process::id();
        if let Some((mem, _)) = perf::stat(me) {
            procs.insert(0, json!({"pid": me, "kind": "plume", "mem": mem, "cpu": 0, "tabs": [], "titles": [], "ext": []}));
        }
        self.procs = json!(procs);
        let tabs: serde_json::Map<String, Value> = per_tab.iter().map(|(id, (m, n))| (id.to_string(), json!([m, *n > 1]))).collect();
        self.js_all(&format!("RAM({})", json!({"tabs": tabs, "procs": self.procs})));
    }

    /// Économie de batterie (#2) et connexion limitée (préchargement, #4).
    fn update_power(&mut self) {
        let c = &self.cfg;
        let pw = perf::power();
        let on = c["batt"] == true && pw.on_battery && (c["battWhen"] != "below" || (pw.percent as u64) <= c["battPct"].as_u64().unwrap_or(20));
        let metered = c["prefetch"] == true && c["prefetchSave"] == true && perf::metered();
        if on != self.batt || metered != self.metered {
            self.batt = on;
            self.metered = metered;
            self.push_page_cfg();
            self.push();
        }
    }

    /// Règles Lite (#5) pour le filtre des requêtes.
    fn sync_lite(&self) {
        let c = &self.cfg;
        let mut l = adblock::LITE.write().unwrap();
        if c["lite"] != true {
            *l = None;
            return;
        }
        let bit = |k: &str, b: u8| if c[k] == true { b } else { 0 };
        let def =
            bit("liteJs", adblock::LITE_JS) | bit("liteImg", adblock::LITE_IMG) | bit("liteFont", adblock::LITE_FONT) | bit("liteAutoplay", adblock::LITE_AUTO);
        let sites = c["liteSites"].as_object().map(|m| m.iter().map(|(h, f)| (h.clone(), f.as_u64().unwrap_or(0) as u8)).collect()).unwrap_or_default();
        *l = Some((def, sites));
    }

    fn lite_set(&mut self, bit: u8, on: bool) {
        let host = import::host_of(&self.tabs[self.active].url);
        if host.is_empty() {
            return;
        }
        let cur = adblock::lite(&host);
        let next = if on { cur | bit } else { cur & !bit };
        let mut sites = self.cfg["liteSites"].as_object().cloned().unwrap_or_default();
        sites.insert(host, json!(next));
        self.cfg["liteSites"] = Value::Object(sites);
        self.sync_lite();
        self.push_page_cfg();
        if let Some(v) = self.active_view() {
            unsafe {
                if let Ok(st) = v.webview().Settings() {
                    let _ = st.SetIsScriptEnabled(next & adblock::LITE_JS == 0);
                }
            }
            let _ = v.reload();
        }
        self.save();
        self.push();
    }

    /// Statistiques (#6) : compteurs par jour (heure locale), jamais envoyés.
    fn stat_add(&mut self, k: &str, n: f64) {
        if self.cfg["stats"] != true {
            return;
        }
        let day = today();
        let e = &mut self.stats["days"][&day];
        e[k] = json!(e[k].as_f64().unwrap_or(0.0) + n);
        self.stats_dirty = true;
    }

    fn push_stats(&self) {
        self.js_all(&format!("STATS({})", self.stats));
    }

    fn refocus(&self) {
        match self.active_view() {
            Some(v) if !self.overlay => {
                let _ = v.focus();
            }
            _ => {
                let _ = self.ui.focus();
                // jamais par-dessus un panneau ouvert (réglages, historique…)
                if self.blank() && !self.overlay {
                    self.js("focusBar()");
                }
            }
        }
    }

    fn active_view(&self) -> Option<&WebView> {
        self.tabs.get(self.active).and_then(|t| t.view.as_ref())
    }

    fn core(&self) -> Option<ICoreWebView2> {
        self.active_view().map(|v| v.webview())
    }

    fn eval_tab(&self, i: usize, js: &str) {
        if let Some(v) = self.tabs.get(i).and_then(|t| t.view.as_ref()) {
            let _ = v.evaluate_script(js);
        }
    }

    fn zoom(&self) -> f64 {
        self.active_view().map_or(1.0, zoom::view_zoom)
    }

    fn starred(&self) -> bool {
        let u = &self.tabs[self.active].url;
        let sp = self.bm_space();
        !u.is_empty() && self.bookmarks.iter().any(|b| b["u"] == *u && marks::here(b, sp))
    }

    fn push(&self) {
        // Avant le premier onglet, il n'y a rien à montrer. Au démarrage, `update_power` passe ici avant que la
        // session soit restaurée dès que le PC est sur batterie ou sur une connexion limitée : sans cette garde,
        // Plume plantait à l'ouverture (« index out of bounds » sur l'onglet actif).
        if self.tabs.is_empty() {
            return;
        }
        let tabs: Vec<Value> = self
            .tabs
            .iter()
            .map(|t| {
                // favicon d'un onglet InPrivate : jamais chargé par l'interface (profil normal) : lettre à la place
                json!({"id": t.id, "t": t.title, "u": t.shown(), "f": if t.private { "" } else { t.fav.as_str() }, "l": t.loading, "p": t.private, "g": t.group, "pin": t.pinned,
                       "s": t.view.is_none() && !t.url.is_empty() && !internal(&t.url), "ram": t.ram,
                       "ns": self.cfg["sleepWl"] == true && strs(&self.cfg["sleepList"]).contains(&import::host_of(&t.url)),
                       "nt": self.has_note(&t.url), "c": t.cont, "au": t.audio, "mu": t.muted, "pip": t.pip, "bc": t.bad_cert.is_some()})
            })
            .collect();
        let t = &self.tabs[self.active];
        // titre de la fenêtre (barre des tâches, Alt+Tab) = onglet actif, toujours à jour
        self.window.set_title(if !t.title.is_empty() {
            &t.title
        } else if t.private {
            "Plume (InPrivate)"
        } else {
            "Plume"
        });
        let host = import::host_of(t.shown());
        let exts: Vec<&Value> = self.exts.iter().filter(|e| e["on"] == true).collect();
        let state = json!({
            "tabs": tabs, "a": t.id, "back": t.back, "fwd": t.fwd, "star": self.starred(), "groups": self.groups,
            "bm": self.bookmarks, "eco": self.eco, "max": self.window.is_maximized(),
            "z": self.zoom(), "closed": !self.closed.is_empty(), "cfg": self.cfg, "bar": self.bars.first(),
            "asleep": self.tabs.iter().filter(|t| t.view.is_none() && !t.url.is_empty()).count(),
            "info": t.info, "priv": t.private, "blocked": t.blocked, "speaking": t.speaking, "host": host,
            "abSite": !adblock::allowed(&host), "darkSite": self.dark_on(&host),
            "vault": {"exists": self.vault.exists(), "unlocked": self.vault.unlocked(), "n": self.vault.items.len(), "hello": self.hello_ready()},
            "dl": self.dl_visible().filter(|d| d["state"] == "run").count(), "dlAny": self.dl_visible().next().is_some(),
            "exts": exts, "extOn": self.ext_on, "ubol": self.ubol_ui(), "restart": self.needs_restart(), "adlist": adblock::count(),
            "dev": self.dev.height() > 0.0, "lang": self.lang(), "hub": hub_look(), "version": VERSION, "repo": REPO, "installed": setup::installed(), "isDefault": self.is_default, "batt": self.batt,
            "spaces": self.spaces_json(), "space": self.x.space, "notesLocked": self.notes.is_none(),
            "split": self.x.split.map(|sp| json!({"a": sp.a, "b": sp.b, "r": sp.ratio})),
            "tint": if self.cfg["adaptive"] == true { json!(t.tint) } else { Value::Null }, "zen": self.x.zen, "pageFs": self.x.page_fs,
            "fs": self.window.fullscreen().is_some(), "daily": if self.cfg["ntpBg"] == "daily" { self.daily.clone() } else { Value::Null },
            "ntpV": self.ntp_v, "ccList": self.cc_list(), "focus": self.focus, "peek": self.x.peek_url, "lite": adblock::lite(&host), "liteSite": self.cfg["liteSites"].get(&host).is_some(), "sidep": self.sidep_ext, "sideR": self.side_r, "popup": self.popup.is_some(),
        });
        self.js(&format!("U({state})"));
    }

    fn push_lists(&self) {
        let h: Vec<&Value> = self.history.iter().take(400).collect();
        self.js(&format!("L({})", json!({ "hist": h })));
    }

    fn push_downloads(&self) {
        self.js(&format!("D({})", Value::Array(self.dl_visible().cloned().collect())));
    }

    /// Les téléchargements que cette fenêtre montre : ceux d'une fenêtre InPrivate ne sont listés que dans une
    /// fenêtre InPrivate (comme dans Chrome).
    fn dl_visible(&self) -> impl Iterator<Item = &Value> {
        let private = self.private_win;
        self.downloads.iter().filter(move |d| guard::dl_shown(d, private))
    }

    /// Plus aucune fenêtre InPrivate : ses téléchargements terminés quittent la liste (un téléchargement encore en
    /// cours la quitte à sa fin). Le fichier enregistré reste sur le disque, là où la personne l'a mis.
    fn dl_forget_private(&mut self) {
        if self.private_win || self.others.iter().any(|w| w.private_win) {
            return;
        }
        self.downloads.retain(guard::dl_kept_without_private);
    }

    /// A cut download keeps its operation, to go on later: let go, with the part already on the disk, when its line
    /// leaves the list.
    fn dl_let_go(&self) {
        let listed = |k: &u32| self.downloads.iter().any(|d| d["id"].as_u64() == Some(*k as u64));
        // (one that runs may be too new for the list)
        let over = |o: &ICoreWebView2DownloadOperation| {
            let mut st = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
            unsafe { o.State(&mut st).is_ok() && st == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED }
        };
        let left: Vec<u32> = DLS.with(|m| m.borrow().iter().filter(|(k, l)| !listed(k) && l.last().is_some_and(over)).map(|(k, _)| *k).collect());
        for op in left.iter().filter_map(|k| DLS.with(|m| m.borrow_mut().remove(k)).and_then(|l| l.last().cloned())) {
            let _ = unsafe { op.Cancel() };
        }
    }

    /// Chaque minute : un téléchargement coupé que le moteur n'a pas repris depuis le passage précédent a échoué
    /// (sans cela il resterait « en cours » pour toujours).
    fn dl_give_up(&mut self) {
        let cut: Vec<u32> = DLS.with(|m| m.borrow().iter().filter(|(_, o)| o.last().is_some_and(|o| unsafe { dl_cut(o) })).map(|(k, _)| *k).collect());
        let before = DL_CUT.with(|c| c.replace(cut.clone()));
        for id in cut.into_iter().filter(|k| before.contains(k)) {
            if let Some(op) = DLS.with(|m| m.borrow_mut().remove(&id)).and_then(|l| l.last().cloned()) {
                let _ = unsafe { op.Cancel() };
            }
            let _ = self.proxy.send_event(Ev::Dl(json!({"id": id, "state": "fail"})));
        }
    }

    /// The window of a download becomes the current one: where its tab is now, or the one that opened its popup window
    /// or peek (which are no tabs).
    fn focus_dl(&mut self, d: &Value) {
        let n = |k: &str| d[k].as_u64().map(|n| n as u32);
        if !n("tab").is_some_and(|t| self.focus_tab(t))
            && let Some(w) = n("wid")
        {
            self.focus_win(w);
        }
    }

    /// « Enregistrer sous » avant un téléchargement (réglage dlAsk) : dossier et nom au choix, ou annulation.
    /// La boîte s'ouvre ici, dans la boucle, et non pendant l'événement de WebView2 (qui attend grâce au report).
    fn dl_ask(&mut self, did: u32) {
        let Some((args, wait, op, mut start)) = DL_WAIT.with(|m| m.borrow_mut().remove(&did)) else { return };
        let path = PathBuf::from(str_of(&start["path"]));
        let name = path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_else(|| "download".into());
        // dernier dossier choisi, sinon celui de Windows (Téléchargements)
        let dir = self.cfg["dlLastDir"].as_str().map(PathBuf::from).filter(|d| d.is_dir()).or_else(|| path.parent().map(PathBuf::from)).unwrap_or_default();
        let ext = std::path::Path::new(&name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let all = i18n::tr("All files");
        let filter = if ext.is_empty() { format!("{all} (*.*)\0*.*\0\0") } else { format!("{} (*.{ext})\0*.{ext}\0{all} (*.*)\0*.*\0\0", ext.to_uppercase()) };
        let chosen = tools07::save_dialog(HWND(self.window.hwnd() as _), &dir.join(&name).to_string_lossy(), &filter, &ext);
        let origin = json!({"tab": start["tab"], "url": start["url"]});
        let cancelled = chosen.is_none();
        // InPrivate : le dossier choisi n'est pas retenu
        let private = start["priv"] == true;
        unsafe {
            match chosen {
                Some(f) => {
                    let _ = args.SetResultFilePath(&HSTRING::from(f.as_path()));
                    if let Some(d) = f.parent().filter(|_| !private) {
                        self.cfg["dlLastDir"] = json!(d.to_string_lossy());
                    }
                    let fs = f.to_string_lossy().into_owned();
                    start["name"] = json!(dl_name(&fs));
                    start["path"] = json!(fs);
                    let _ = track_dl(&op, did, &self.proxy, start);
                }
                None => {
                    let _ = args.SetCancel(true);
                }
            }
            let _ = wait.Complete();
        }
        // annulé : l'onglet vide ouvert par le lien n'a plus de raison d'être
        if cancelled {
            self.dl_tab_cleanup(&origin);
        }
    }

    /// Lien ouvert dans un nouvel onglet qui n'était qu'un téléchargement : l'onglet vide se ferme et on revient
    /// à l'onglet d'origine, comme dans Chrome (sa page reste ouverte, cachée, jusqu'à la fin du téléchargement).
    fn dl_tab_cleanup(&mut self, s: &Value) {
        let Some(i) = s["tab"].as_u64().and_then(|t| self.idx(t as u32)) else { return };
        let t = &self.tabs[i];
        let empty = t.opener != 0 && !t.back && (t.url == str_of(&s["url"]) || t.title.is_empty() || t.title == t.url);
        if !empty || self.tabs.len() < 2 {
            return;
        }
        let (id, opener, url) = (t.id, t.opener, t.url.clone());
        if i != self.active {
            // ouvert en arrière-plan (clic du milieu) : il disparaît sans toucher à l'onglet affiché
            if self.x.split.is_some_and(|sp| sp.a == id || sp.b == id) {
                self.unsplit();
            }
            let t = self.tabs.remove(i);
            if i < self.active {
                self.active -= 1;
            }
            self.release_view(t.id, t.view);
            self.gc_groups();
            self.push();
            return;
        }
        self.close_tab(i);
        // pas dans « Rouvrir l'onglet fermé » : ce n'était qu'un lien de téléchargement
        if self.closed.last().is_some_and(|c| c["u"] == url.as_str()) {
            self.closed.pop();
        }
        if let Some(k) = self.idx(opener) {
            self.activate(k);
        }
    }

    /// Argument de lancement → adresse : un fichier existant (page .html ouverte depuis l'Explorateur) devient file:///.
    fn open_arg(&self, s: &str) -> String {
        let p = std::path::Path::new(s);
        if p.is_absolute() && p.is_file() {
            let mut u = String::from("file:///");
            for c in p.to_string_lossy().chars() {
                match c {
                    '\\' => u.push('/'),
                    ' ' => u.push_str("%20"),
                    '%' => u.push_str("%25"),
                    '#' => u.push_str("%23"),
                    '?' => u.push_str("%3F"),
                    c => u.push(c),
                }
            }
            return u;
        }
        self.to_url(s)
    }

    /// Lien reçu d'un autre lancement de Plume (lien cliqué dans une autre application) : nouvel onglet au premier plan.
    fn remote_open(&mut self, u: &str) {
        let url = self.open_arg(u.trim());
        // jamais dans une fenêtre InPrivate : une fenêtre normale déjà ouverte le reçoit (sinon une nouvelle, plus bas)
        if !url.is_empty()
            && self.private_win
            && let Some(i) = self.others.iter().position(|w| !w.private_win)
        {
            self.bring(i);
        }
        self.window.set_minimized(false);
        self.window.set_visible(true);
        self.window.set_focus();
        unsafe {
            let _ = SetForegroundWindow(HWND(self.window.hwnd() as _));
        }
        if url.is_empty() {
            return; // Plume relancé sans lien : la fenêtre passe simplement devant
        }
        if self.private_win {
            self.want_window.push(WinReq { url: Some(url), private: false, tab: None, restore: vec![], active: 0, pos: None, space: 0 });
        } else {
            // un panneau ouvert (réglages, menu) se referme : la page du lien s'affiche dessous
            self.js("mode && setMode(null)");
            self.open_cont = self.cont_site(&url);
            self.new_tab(Some(url), true, false);
        }
    }

    /// Adresse à ouvrir dans un nouvel onglet, selon sa provenance : seul endroit où se décide quels schémas une
    /// page (popup, coup d'œil, extension, navigation refusée de l'interface) ou un glisser-déposer peut ouvrir.
    fn open_from(&mut self, u: &str, src: guard::Src, how: How) {
        let url = if src == guard::Src::Typed { self.to_url(u) } else { u.trim().to_string() };
        if !guard::may_open(&url, src) {
            return;
        }
        let private = self.tabs.get(self.active).is_some_and(|t| t.private) || self.private_win;
        match how {
            How::Window => self.want_window.push(WinReq { url: Some(url), private, tab: None, restore: vec![], active: 0, pos: None, space: 0 }),
            _ => self.new_tab(Some(url), how == How::Front, private),
        }
    }

    /// Relu quand une fenêtre reprend le focus (retour des Paramètres Windows).
    fn check_default(&mut self) {
        let d = defbrowser::is_default();
        if d != self.is_default {
            self.is_default = d;
            if d {
                self.toast("def.done");
            }
        }
    }

    fn push_exts(&self) {
        let rec: Vec<Value> = ext::RECOMMENDED.iter().map(|(id, n, k)| json!({"store": id, "name": n, "k": k})).collect();
        self.js(&format!("X({})", json!({"list": self.exts, "rec": rec, "on": self.ext_on, "upd": self.extupd_ui()})));
    }

    /// The logins as the interface lists them, without their passwords; none while the vault is locked.
    fn vault_js(&self) -> String {
        let list: Vec<Value> = if self.vault.unlocked() {
            self.vault.items.iter().enumerate().map(|(i, it)| json!({"i": i, "o": it["o"], "u": it["u"], "s": guard::login_scheme(it), "t": it["t"]})).collect()
        } else {
            vec![]
        };
        format!("P({})", Value::Array(list))
    }

    /// Every change of the vault goes to all windows: each one shows its own list.
    fn push_vault(&self) {
        self.js_all(&self.vault_js());
    }

    fn lock_vault(&mut self) {
        self.vault.lock();
        self.drop_choices();
        self.push_vault();
        self.push_all();
    }

    /// Puts `bytes` on the clipboard, then forgets them. → the number of that copy, None when Windows refused.
    fn copy(&self, fmt: u32, mut bytes: Vec<u8>, secret: bool) -> Option<u32> {
        let n = clip::copy(Some(HWND(self.window.hwnd() as _)), fmt, &bytes, secret);
        zeroize::Zeroize::zeroize(&mut bytes);
        n
    }

    /// A password that is still on the clipboard leaves it; what was copied since stays.
    fn uncopy(&mut self) {
        if let Some(n) = self.copied.take()
            && clip::clear_if_ours(Some(HWND(self.window.hwnd() as _)), n) == clip::Clear::Held
        {
            self.copied = Some(n);
        }
    }

    fn uncopy_later(&self, secs: u64) {
        let (n, p) = (self.copied, self.proxy.clone());
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(secs));
            let _ = p.send_event(Ev::Do(Box::new(move |app: &mut App| {
                if n.is_some() && app.copied == n {
                    app.uncopy();
                    if app.copied.is_some() {
                        app.uncopy_later(2); // (held by another program)
                    }
                }
            })));
        });
    }

    fn needs_restart(&self) -> bool {
        let forced_eco = plume_ui::launch::args().into_iter().any(|a| a == "--eco");
        settings::items().iter().any(|i| i.rs && self.cfg[&i.k] != self.boot[&i.k] && !(i.k == "eco" && forced_eco))
    }

    fn dark_on(&self, host: &str) -> bool {
        if self.cfg["darkAll"] == true { !strs(&self.cfg["light"]).iter().any(|h| h == host) } else { strs(&self.cfg["dark"]).iter().any(|h| h == host) }
    }

    fn save(&mut self) {
        let Some(f) = self.file.as_ref().filter(|_| !self.ending) else { return };
        let here = std::iter::once((self.private_win, &self.tabs, self.active, &self.x));
        let all = here.chain(self.others.iter().map(|w| (w.private_win, &w.tabs, w.active, &w.x)));
        let open: Vec<(bool, Value)> = all.filter_map(|(private, tabs, a, x)| Some((private, kept_window(tabs, a, x)?))).collect();
        if open.iter().any(|w| !w.0) {
            self.kept = None; // a normal window has pages again: the session is what is open
        }
        let mut wins: Vec<Value> = self.kept.iter().cloned().chain(open.into_iter().map(|w| w.1)).collect();
        let first = if wins.is_empty() { json!({"session": [], "active": 0}) } else { wins.remove(0) };
        let data = json!({"bookmarks": self.bookmarks, "history": self.history, "session": first["session"], "windows": wins,
                          "groups": self.groups, "active": first["active"], "space": first["space"], "cfg": self.cfg, "pwhosts": self.pw_hosts,
                          "spaces": self.spaces, "lost": self.lost});
        store::save_state(f, data.to_string().into_bytes());
        // (each page with a blocked advert changes it: its write must not hold the window)
        if std::mem::take(&mut self.stats_dirty) {
            store::later(&f.with_file_name("stats.json"), self.stats.to_string().into_bytes());
        }
    }

    /// The page of the tab `id` goes to the top of the history. `same`: it changed its address without a new document.
    fn record_history(&mut self, id: u32, same: bool) {
        let now = now_ms();
        let Some(t) = self.tab_mut(id) else { return };
        if !t.url.starts_with("http") || t.private || !t.committed {
            return;
        }
        // (a map being moved, a list being filtered: one address after the other, only the last one stays)
        let burst = std::mem::replace(&mut t.step, same.then(|| (t.url.clone(), now))).filter(|s| same && now.saturating_sub(s.1) < STEP_MS);
        let (u, title, fav) = (t.url.clone(), t.title.clone(), t.fav.clone());
        visit(&mut self.history, burst.map(|b| b.0).as_deref(), json!({"u": u, "t": title, "f": fav, "n": now}));
    }

    fn toggle_star(&mut self) {
        let sp = self.bm_space();
        let t = &self.tabs[self.active];
        if t.url.is_empty() {
            return;
        }
        // retiré : l'interface propose de le remettre à sa place
        let mut gone = Value::Null;
        if let Some(p) = self.bookmarks.iter().position(|b| b["u"] == t.url && marks::here(b, sp)) {
            gone = self.bookmarks.remove(p);
            gone["at"] = json!(p);
            // (it may have been added in several spaces while each had its own)
            self.bookmarks.retain(|b| b["u"] != t.url || !marks::here(b, sp));
        } else {
            let title = if t.title.is_empty() { t.url.clone() } else { t.title.clone() };
            let mut b = json!({"u": t.url, "t": title, "f": t.fav});
            // favoris séparés par espace (#7)
            if let Some(sp) = sp {
                b["sp"] = json!(sp);
            }
            self.bookmarks.push(b);
        }
        self.save();
        self.push();
        self.js(&format!("starDone({gone})"));
    }

    /// Panneau / menu ouvert par-dessus la page : on prend d'abord une photo de la page
    /// pour l'afficher figée dessous (la page ne « disparaît » plus), puis on la masque.
    fn set_overlay(&mut self, on: bool, focus_page: bool) {
        if on {
            self.popup = None;
        }
        if on != self.overlay {
            self.overlay = on;
            if on {
                self.push_lists();
            } else {
                self.ovr_full = false;
                self.ovr_rects.clear();
            }
            self.relayout();
        }
        if !on
            && focus_page
            && let Some(v) = self.active_view()
        {
            let _ = v.focus();
        }
    }

    fn cmd(&mut self, c: Cmd) {
        let n = self.tabs.len();
        match c {
            Cmd::NewTab => {
                let p = self.private_win;
                self.new_tab(None, true, p)
            }
            Cmd::NewWindow => self.want_window.push(WinReq { url: None, private: false, tab: None, restore: vec![], active: 0, pos: None, space: 0 }),
            Cmd::Private => self.want_window.push(WinReq { url: None, private: true, tab: None, restore: vec![], active: 0, pos: None, space: 0 }),
            Cmd::Close => self.close_tab(self.active),
            Cmd::Reopen => {
                if let Some(x) = self.closed.pop() {
                    self.open_kept(&x);
                }
            }
            Cmd::Next => self.activate((self.active + 1) % n),
            Cmd::Prev => self.activate((self.active + n - 1) % n),
            Cmd::Nth(k) => self.activate(k.min(n - 1)),
            Cmd::Last => self.activate(n - 1),
            Cmd::Focus => {
                let _ = self.ui.focus();
                self.js("focusBar(true)");
            }
            Cmd::Zoom0 => self.zoom_step(0.0),
            Cmd::Star => self.toggle_star(),
            Cmd::BmBar => {
                let on = self.cfg["bmbar"] != true;
                self.cfg["bmbar"] = json!(on);
                self.push();
            }
            Cmd::Dev => self.dev_toggle(),
            Cmd::UiDev => self.ui.open_devtools(),
            Cmd::PageFocus => {
                if self.overlay {
                    self.js("pageClicked()");
                }
            }
            Cmd::History => {
                let _ = self.ui.focus();
                self.js("openPanel('hist')");
            }
            Cmd::Downloads => {
                let _ = self.ui.focus();
                self.js("openPanel('dl')");
            }
            Cmd::Reader => self.reader(),
            Cmd::Tasks => {
                let _ = self.ui.focus();
                self.js("openPage('tasks')");
            }
            Cmd::Palette => {
                let _ = self.ui.focus();
                self.js("openPalette()");
            }
            Cmd::TabSearch => {
                let _ = self.ui.focus();
                self.js("openTabSearch()");
            }
            Cmd::Split => self.split_toggle(),
            Cmd::Zen => self.toggle_zen(),
            Cmd::Fullscreen => self.toggle_fullscreen(),
            Cmd::Space(n) => {
                if self.cfg["spaces"] == true {
                    self.space_nth(n)
                }
            }
        }
    }

    fn reader(&self) {
        let c = &self.cfg;
        let tr = i18n::tr;
        let t = json!({"smaller": tr("Smaller text"), "larger": tr("Larger text"), "theme": tr("Theme"), "listen": tr("Listen"), "close": tr("Close reader")});
        let o = json!({"size": c["readerSize"], "theme": c["readerTheme"], "lang": self.lang(), "rate": c["ttsRate"], "t": t});
        self.eval_tab(self.active, &format!("window.__plume&&__plume.reader({o})"));
    }

    /// The code of the language in use ("en", "fr", "ja"…): the Language setting, "auto" being the language chosen
    /// for Plume, otherwise Windows' (see i18n.rs; set at start and when the setting changes).
    fn lang(&self) -> &'static str {
        i18n::code()
    }

    /* ---------- Réglages ---------- */

    fn set_cfg(&mut self, k: &str, v: Value) {
        self.cfg[k] = v;
        self.cfg_effect(k);
        if matches!(k, "ab" | "allow" | "dark" | "light" | "darkAll") {
            self.push_page_cfg();
        }
        self.save();
        self.push();
    }

    /// Effet immédiat d'un réglage (au-delà de l'interface, qui lit la config à chaque état).
    fn cfg_effect(&mut self, k: &str) {
        if matches!(k, "palette" | "palKey" | "tabSearch" | "tsKey" | "split" | "splitKey" | "zen" | "zenKey") {
            self.sync_keys();
        }
        if k == "spaces" && self.cfg["spaces"] != true {
            self.spaces_off();
        }
        if k == "split" && self.cfg["split"] != true {
            self.in_every_window(|app| app.unsplit());
        }
        if k == "notesScope" || k == "notes" {
            self.push();
        }
        if k.starts_with("ram") || k == "ram" {
            self.poller();
        }
        if k.starts_with("lite") {
            self.sync_lite();
            self.push_page_cfg();
        }
        if k.starts_with("prefetch")
            || k.starts_with("sleep")
            || k.starts_with("peek")
            || k.starts_with("gest")
            || k.starts_with("nav")
            || k.starts_with("pw")
            || matches!(k, "adaptive" | "customCss" | "ccMode")
        {
            self.push_page_cfg();
        }
        if k.starts_with("batt") {
            self.update_power();
        }
        match k {
            "zen" if self.cfg["zen"] == "off" || (self.cfg["zen"] == "fullscreen" && self.window.fullscreen().is_none()) => {
                self.x.zen = false;
                self.relayout();
            }
            "ntpBg" => self.daily_check(),
            "focus" if self.cfg["focus"] != true => self.focus_stop(),
            "focusSites" => {
                if let Ok(mut f) = tools07::FOCUS.write()
                    && let Some(f) = f.as_mut()
                {
                    f.sites = strs(&self.cfg["focusSites"]);
                }
            }
            "hello" => self.hello_toggle(),
            "lang" => i18n::set(self.cfg["lang"].as_str().unwrap_or("auto")),
            "clearExit" | "clrStorage" | "clearKeep" => self.save_visited(),
            "dlAsk" => DL_ASK.store(self.cfg["dlAsk"] != false, Ordering::Relaxed),
            "containers" | "contList" | "privReport" | "prCount" => self.push(),
            "ab" => adblock::ON.store(self.cfg["ab"].as_bool().unwrap_or(true), Ordering::Relaxed),
            "allow" => {
                let now = strs(&self.cfg["allow"]);
                let was = std::mem::replace(&mut *adblock::ALLOW.write().unwrap(), now.clone());
                self.ubol_follow(&was, &now);
            }
            "tracking" | "theme" => {
                self.apply_profile();
                let dark: i32 = (theme_of(&self.cfg) != "light") as i32;
                self.in_every_window(|app| unsafe {
                    let _ = DwmSetWindowAttribute(HWND(app.window.hwnd() as _), DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
                });
            }
            "uiScale" => {
                self.in_every_window(|app| {
                    let _ = app.ui.zoom(app.ui_scale());
                    app.relayout();
                });
            }
            // (the pages of the other spaces take it when their view changes site)
            "pageZoom" => self.in_every_window(|app| (0..app.tabs.len()).for_each(|i| app.zoom_apply(app.tabs[i].id))),
            "zoomSite" if self.cfg["zoomSite"] == false => self.zoom_forget(),
            _ => {}
        }
    }

    /// Après un changement de mode ou une réinitialisation : réapplique tout.
    fn cfg_effect_all(&mut self) {
        for k in ["ab", "allow", "tracking", "uiScale", "pageZoom", "ram", "lite", "batt", "palette", "zen", "ntpBg", "dlAsk", "lang", "clearExit"] {
            self.cfg_effect(k);
        }
        for k in ["spaces", "split", "focus", "focusSites"] {
            self.cfg_effect(k);
        }
        // (switched on, it would ask for Windows Hello)
        if self.cfg["hello"] != true && self.vault.hello_path().exists() {
            self.cfg_effect("hello");
        }
        self.push_page_cfg();
        self.save();
        self.push();
    }

    /// Envoie la configuration (pubs, mode sombre) aux pages ouvertes et aux suivantes.
    /// Un seul script de configuration par vue : le nouveau est posé avant que l'ancien soit retiré (aucun document
    /// ne naît sans configuration).
    fn push_page_cfg(&mut self) {
        let js = self.cfg_script();
        let pages: HashMap<u32, String> = self.every_tab().filter(|t| t.view.is_some()).map(|t| (t.id, self.page_cfg_js(&t.url))).collect();
        for t in self.every_tab_mut() {
            let (Some(v), Some(page)) = (&t.view, pages.get(&t.id)) else { continue };
            let core = v.webview();
            if let Some(id) = add_doc_script(&core, &js) {
                if !t.cfg_js.is_empty() {
                    unsafe {
                        let _ = core.RemoveScriptToExecuteOnDocumentCreated(&HSTRING::from(t.cfg_js.as_str()));
                    }
                }
                t.cfg_js = id;
            }
            // page déjà ouverte (ses scripts tournent) : seulement ce qui concerne son site
            let _ = v.evaluate_script(page);
        }
    }

    fn apply_profile(&self) {
        unsafe {
            let Ok(p) = self.ui.webview().cast::<ICoreWebView2_13>().and_then(|c| c.Profile()) else { return };
            let scheme = match Some(theme_of(&self.cfg)) {
                Some("light") => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT,
                Some("system") => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_AUTO,
                _ => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK,
            };
            let _ = p.SetPreferredColorScheme(scheme);
            if let Ok(p3) = p.cast::<ICoreWebView2Profile3>() {
                let lvl = match self.cfg["tracking"].as_str() {
                    Some("off") => COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_NONE,
                    Some("basic") => COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_BASIC,
                    Some("strict") => COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_STRICT,
                    _ => COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_BALANCED,
                };
                let _ = p3.SetPreferredTrackingPreventionLevel(lvl);
            }
        }
    }

    fn toggle_list(&mut self, key: &str, item: &str) {
        let mut l = strs(&self.cfg[key]);
        if let Some(p) = l.iter().position(|h| h == item) {
            l.remove(p);
        } else {
            l.push(item.to_string());
        }
        self.set_cfg(key, json!(l));
    }

    fn restart(&mut self) {
        // un téléchargement en cours s'arrêterait : on demande d'abord
        if self.dl_count() > 0 && !self.confirm_quit() {
            return;
        }
        self.save();
        store::flush(Duration::from_secs(5));
        // version installée : toujours le plume.exe du dossier (une mise à jour a pu le remplacer)
        if let Ok(exe) = if setup::installed() { Ok(setup::exe()) } else { std::env::current_exe() } {
            // sans le lien d'un lancement « --single-argument » (la session rouvre les onglets)
            let mut a: Vec<String> = plume_ui::launch::args()
                .into_iter()
                .take_while(|a| a != "--single-argument")
                .filter(|a| !a.starts_with("--restarted") && a != "--eco")
                .collect();
            a.push(format!("--restarted={}", std::process::id()));
            if std::process::Command::new(exe).args(a).spawn().is_ok() {
                self.quit = true;
            }
        }
    }

    /* ---------- Mises à jour (GitHub Releases) ---------- */

    /// Version installée = dernière version publiée ? Vérifié à chaque démarrage (une fois, quel que soit le
    /// nombre de fenêtres) et sur demande, par la redirection de releases/latest : pas d'appel à l'API.
    /// Since 2.0.0 Plume Web has its own version: it is compared with Plume Web's entry in the release's apps.json,
    /// never with the suite's tag (1.10.0 against v2.0.0 would offer an update for ever). No apps.json (an older
    /// release): nothing to offer. `tag` sent to the page is Plume Web's version, the one it shows.
    fn update_check(&mut self, auto: bool) {
        if auto && std::mem::replace(&mut self.upd_auto, true) {
            return; // le résultat de la première vérification arrive dans toutes les fenêtres
        }
        let p = self.proxy.clone();
        std::thread::spawn(move || {
            let v = match update::app_release("web", VERSION) {
                Ok(update::AppRelease { newer: Some(v), page, .. }) => json!({"state": "available", "tag": v, "page": page}),
                Ok(r) => json!({"state": "latest", "tag": VERSION, "page": r.page}),
                Err(e) => json!({"state": "error", "err": e}),
            };
            let _ = p.send_event(Ev::Upd(v));
        });
    }

    /// Télécharge PlumeSetup.exe, vérifie son SHA-256 et l'installe ; il ne reste qu'à redémarrer.
    /// Plume Web alone (`--update web`), with Plume Suite and the installer kept next to the apps: the other apps,
    /// maybe open, are not touched (no "restart them"); Plume Suite then offers each of their updates on its cards,
    /// from that installer, without another download.
    fn update_install(&mut self) {
        if self.upd_busy || !setup::installed() {
            return;
        }
        self.upd_busy = true;
        let p = self.proxy.clone();
        let dir = setup::data_dir().join("updates");
        std::thread::spawn(move || {
            let send = |v: Value| {
                let _ = p.send_event(Ev::Upd(v));
            };
            let res = (|| -> Res<String> {
                // fichier et empreinte via l'API ; « Réessayer » reprend sa réponse récente au lieu de la redemander
                let r = update::latest_cached()?;
                // Plume Web's version in that release (its apps.json); none, or not newer: nothing to install
                let web = update::catalog::fetch(&r.tag).ok().flatten().and_then(|c| c.newer_for("web", VERSION));
                let Some(v) = web else { return Err(i18n::tr("Plume is already up to date").into()) };
                let a = r.asset.ok_or(i18n::tr("this release has no installer"))?;
                send(json!({"state": "downloading", "tag": v, "pct": 0, "page": r.page}));
                // recv : les données arrivent (avant, l'interface affiche « Connexion à GitHub… »)
                let file =
                    update::download(&a, &r.tag, &dir, &mut |pct| send(json!({"state": "downloading", "tag": v, "pct": pct, "page": r.page, "recv": true})))?;
                send(json!({"state": "installing", "tag": v, "page": r.page}));
                update::install_apps(&file, &["web"])?;
                let _ = std::fs::remove_file(&file);
                Ok(v)
            })();
            send(match res {
                Ok(tag) => json!({"state": "ready", "tag": tag}),
                Err(e) => json!({"state": "failed", "err": e}),
            });
        });
    }

    fn update_restart(&mut self) {
        if self.upd["state"] == "ready" {
            self.restart();
        }
    }

    /* ---------- Groupes d'onglets ---------- */

    /// Les onglets épinglés restent toujours en tête (ordre conservé).
    fn order_pins(&mut self) {
        let aid = self.tabs.get(self.active).map(|t| t.id);
        self.tabs.sort_by_key(|t| !t.pinned);
        if let Some(a) = aid.and_then(|a| self.idx(a)) {
            self.active = a;
        }
    }

    /// Groups without a tab left go. (A window still to open may bring tabs of a group.)
    fn gc_groups(&mut self) {
        let mut used: std::collections::HashSet<u64> = self.every_tab().map(|t| t.group as u64).collect();
        for r in &self.want_window {
            used.extend(r.tab.iter().map(|t| t.group as u64).chain(r.restore.iter().filter_map(|t| t["g"].as_u64())));
        }
        let kept = self.kept.iter().filter_map(|w| w["session"].as_array()).flatten();
        used.extend(self.lost.iter().chain(kept).filter_map(|t| t["g"].as_u64()));
        self.groups.retain(|g| g["id"].as_u64().is_some_and(|id| used.contains(&id)));
    }

    /// Range l'onglet juste après le dernier onglet de son groupe (les groupes restent contigus).
    fn regroup(&mut self, i: usize) {
        let g = self.tabs[i].group;
        let aid = self.tabs[self.active].id;
        let t = self.tabs.remove(i);
        let pos = if g == 0 { i.min(self.tabs.len()) } else { self.tabs.iter().rposition(|x| x.group == g).map_or(i.min(self.tabs.len()), |p| p + 1) };
        self.tabs.insert(pos, t);
        self.active = self.idx(aid).unwrap_or(0);
    }

    /* ---------- Mots de passe ---------- */

    /// Remplit l'identifiant choisi dans la page de l'onglet `i`, et seulement dans le document qui l'a demandé :
    /// même origine (schéma, hôte, port) et même document (`nav`). Windows Hello d'abord si demandé.
    /// `frame` : un cadre de la page qui a demandé, avec l'adresse de son document (frames.rs).
    fn fill(&mut self, i: usize, item: &Value, frame: Option<(frames::FrameAt, &str)>) {
        let nav = self.tabs[i].nav;
        let url = frame.map_or_else(|| self.tabs[i].url.clone(), |f| f.1.to_string());
        let at = frame.map(|f| f.0);
        if guard::login_fit(item, &url) == guard::Fit::No {
            return;
        }
        if self.hello_gate(i, item, &url, nav, at) {
            return; // Windows Hello d'abord (#24)
        }
        self.fill_now(i, item, &url, nav, at);
    }

    pub fn fill_now(&mut self, i: usize, item: &Value, url: &str, nav: u64, frame: Option<frames::FrameAt>) {
        let t = &self.tabs[i];
        let origin = site07::origin(url).unwrap_or_default();
        // l'onglet a changé de document ou de site depuis la demande (fenêtre renvoyée ailleurs par la page qui
        // l'a ouverte, redirection…) : rien n'est rempli
        if t.nav != nav || origin.is_empty() {
            return;
        }
        // la page vérifie elle-même son origine juste avant de remplir (le document a pu changer entre-temps)
        let js = format!("window.__plume&&__plume.fill({},{},{})", item["u"], item["p"], json!(origin));
        match frame {
            // un cadre : seulement s'il montre encore le document qui a demandé, et dans ce cadre seulement
            Some(at) => {
                if at.alive_in(t.id) {
                    self.pw_used = Instant::now();
                    at.run(t.id, &js);
                }
            }
            None => {
                if site07::origin(&t.url).unwrap_or_default() != origin {
                    return;
                }
                self.pw_used = Instant::now();
                self.eval_tab(i, &js);
            }
        }
    }

    /// Une page demande des identifiants (champ de connexion sélectionné). `trusted` : la personne vient de cliquer
    /// ou de taper dans la page. Ne sont proposés que les identifiants de cette origine (remplis tout de suite s'il
    /// n'y en a qu'un et que la personne agit), et ceux d'un autre hôte du même site (proposés dans la barre,
    /// la personne choisit). Jamais ceux d'un site https sur une page http.
    /// `frame` : la demande vient d'un cadre de la page (frames.rs) ; `url` est alors l'adresse de son document.
    fn pw_request(&mut self, i: usize, url: &str, trusted: bool, frame: Option<frames::FrameAt>) {
        if !self.vault.exists() {
            return;
        }
        let host = import::host_of(url);
        if self.vault.unlocked() {
            let mut exact = vec![];
            let mut offer = vec![];
            for (k, x) in self.vault.items.iter().enumerate() {
                match guard::login_fit(x, url) {
                    guard::Fit::Exact => exact.push(k),
                    guard::Fit::Offer => offer.push(k),
                    guard::Fit::No => {}
                }
            }
            if trusted && exact.len() == 1 {
                let item = self.vault.items[exact[0]].clone();
                if self.tabs[i].info.as_ref().is_some_and(|x| x["k"] == "choose") {
                    self.tabs[i].info = None;
                }
                return self.fill(i, &item, frame.map(|f| (f, url)));
            }
            let ids: Vec<usize> = exact.iter().chain(offer.iter()).copied().collect();
            if ids.is_empty() {
                return;
            }
            // un identifiant d'un autre hôte porte le nom de cet hôte dans la barre
            let list: Vec<String> = ids
                .iter()
                .map(|k| {
                    let x = &self.vault.items[*k];
                    let u = str_of(&x["u"]);
                    if exact.contains(k) { u } else { format!("{u} · {}", str_of(&x["o"])) }
                })
                .collect();
            let mut bar = json!({"k": "choose", "host": host, "list": list, "ids": ids, "url": url, "nav": self.tabs[i].nav});
            if let Some(f) = frame {
                bar["frame"] = f.json();
            }
            self.tabs[i].info = Some(bar);
        } else if self.pw_hosts.iter().any(|h| *h == host || guard::same_owner(h, &host)) {
            let mut bar = json!({"k": "unlock", "host": host});
            if let Some(f) = frame {
                bar["frame"] = f.json();
                bar["url"] = json!(url);
            }
            self.tabs[i].info = Some(bar);
        }
        if i == self.active {
            self.push();
        }
    }

    /// « Enregistrer » sur la barre de l'onglet `i` : ses propres identifiants, pour l'hôte que la barre nomme.
    fn save_pending(&mut self, i: usize, bar_host: &str) {
        let Some(p) = self.tabs[i].pend_pw.take() else { return };
        if p["o"] == bar_host && self.vault.unlocked() {
            self.save_login(p);
        }
    }

    fn save_login(&mut self, p: Value) {
        let pw = str_of(&p["p"]);
        if self.vault.upsert(p) {
            if self.vault_save() {
                self.toast("pw-saved");
            }
            self.pw_hibp_one(&pw);
            self.push_vault();
        }
    }

    /// Writes the vault; refused (disk full, file held), the person knows it and nothing pretends to be saved.
    fn vault_save(&mut self) -> bool {
        let ok = self.vault.save().is_ok();
        if !ok {
            self.toast("pw-fail");
        }
        ok
    }

    /// The vault has just been opened. `saves`: by the dialog that "Save" shows (or by making the first vault), so the
    /// login of that bar is saved. The other bars that propose to save a login are only brought up to date.
    fn after_unlock(&mut self, saves: bool) {
        self.load_notes();
        self.pw_used = Instant::now();
        if !saves {
            self.forget_ask();
        }
        let i = self.active;
        let id = self.tabs[i].id;
        let items = std::mem::take(&mut self.vault.items);
        let (mut asked, mut here) = (vec![], None);
        for t in self.every_tab_mut().filter(|t| t.info.as_ref().is_some_and(|x| x["k"] == "save")) {
            if vault::settle(&items, &mut t.pend_pw, &mut t.info) {
                asked.extend(t.pend_pw.take());
                let bar = t.info.take();
                if t.id == id {
                    here = bar;
                }
            }
        }
        self.vault.items = items;
        for p in asked {
            self.save_login(p);
        }
        self.sync_pw_hosts();
        let unlock = self.tabs[i].info.as_ref().is_some_and(|x| x["k"] == "unlock");
        if unlock {
            here = self.tabs[i].info.take();
        }
        if let Some(bar) = here {
            // la personne vient de déverrouiller pour ce site : comme un clic dans le champ (d'un cadre : s'il montre
            // toujours le document qui a demandé)
            match frames::FrameAt::of(&bar["frame"]) {
                Some(at) => {
                    if at.alive_in(self.tabs[i].id) {
                        self.pw_request(i, &str_of(&bar["url"]), unlock, Some(at));
                    }
                }
                None => {
                    let url = self.tabs[i].url.clone();
                    self.pw_request(i, &url, unlock, None);
                }
            }
        }
        if !self.others.is_empty() {
            self.push_all();
        }
    }

    /// A click on "Save" that waited for the vault does not wait any more.
    fn forget_ask(&mut self) {
        for b in self.every_tab_mut().filter_map(|t| t.info.as_mut()?.as_object_mut()) {
            b.remove("ask");
        }
    }

    /// The bars that offer a choice of logins name them by their place in the vault: gone when these places change.
    fn drop_choices(&mut self) {
        for t in self.every_tab_mut().filter(|t| t.info.as_ref().is_some_and(|x| x["k"] == "choose")) {
            t.info = None;
        }
    }

    fn sync_pw_hosts(&mut self) {
        if self.vault.unlocked() {
            let mut h: Vec<String> = self.vault.items.iter().filter_map(|x| x["o"].as_str().map(String::from)).collect();
            h.sort();
            h.dedup();
            self.pw_hosts = h;
            self.save();
        }
    }

    fn import_csv(&mut self) {
        if !self.vault.unlocked() {
            return;
        }
        let Some(path) = open_file(HWND(self.window.hwnd() as _), "CSV (*.csv)\0*.csv\0*.*\0*.*\0\0") else { return };
        let mut data = std::fs::read(&path).unwrap_or_default();
        let mut text = import::text_of(&data);
        let found = import::parse_csv(&text);
        zeroize::Zeroize::zeroize(&mut data);
        zeroize::Zeroize::zeroize(&mut text);
        let Some(items) = found else { return self.toast("pw-csv-bad") };
        let mut before = self.vault.items.clone();
        let mut n = 0;
        for it in items {
            n += self.vault.upsert(it) as usize;
        }
        if n == 0 || self.vault_save() {
            self.js(&format!("pwImported({n})"));
        } else {
            // not on the disk: the list says so too, and the person still has the file to try again (pw-fail is shown)
            std::mem::swap(&mut self.vault.items, &mut before);
        }
        before.iter_mut().for_each(vault::wipe);
        self.sync_pw_hosts();
        self.push_vault();
        self.push();
    }

    /* ---------- Extensions ---------- */

    fn profile7(&self) -> Option<ICoreWebView2Profile7> {
        unsafe { self.ui.webview().cast::<ICoreWebView2_13>().ok()?.Profile().ok()?.cast().ok() }
    }

    fn refresh_exts(&self) {
        if !self.ext_on {
            return;
        }
        let Some(p7) = self.profile7() else { return };
        let p = self.proxy.clone();
        unsafe {
            let _ = p7.GetBrowserExtensions(&ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |_, list| {
                let mut out = vec![];
                let answered = list.is_some();
                if let Some(l) = list {
                    let mut n = 0u32;
                    l.Count(&mut n)?;
                    for i in 0..n {
                        let e = l.GetValueAtIndex(i)?;
                        let (mut id, mut name, mut on) = (PWSTR::null(), PWSTR::null(), BOOL(0));
                        e.Id(&mut id)?;
                        e.Name(&mut name)?;
                        e.IsEnabled(&mut on)?;
                        out.push(json!({"id": webview2_com::take_pwstr(id), "name": webview2_com::take_pwstr(name), "on": on.as_bool()}));
                    }
                }
                let _ = p.send_event(Ev::ExtList(answered.then_some(out)));
                Ok(())
            })));
        }
    }

    /// Applique une action à une extension installée (activer / désactiver / supprimer).
    fn with_ext(&self, id: String, action: &'static str, on: bool) {
        let wid = self.wid;
        let Some(p7) = self.profile7() else { return };
        let p = self.proxy.clone();
        unsafe {
            let _ = p7.GetBrowserExtensions(&ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |_, list| {
                let Some(l) = list else { return Ok(()) };
                let mut n = 0u32;
                l.Count(&mut n)?;
                for i in 0..n {
                    let e = l.GetValueAtIndex(i)?;
                    let mut eid = PWSTR::null();
                    e.Id(&mut eid)?;
                    if webview2_com::take_pwstr(eid) != id {
                        continue;
                    }
                    let p2 = p.clone();
                    let done = Box::new(move |_| {
                        let _ = p2.send_event(Ev::Ui(wid, r#"{"c":"ext-list"}"#.into()));
                        Ok(())
                    });
                    if action == "remove" {
                        e.Remove(&BrowserExtensionRemoveCompletedHandler::create(done))?;
                    } else {
                        e.Enable(on, &BrowserExtensionEnableCompletedHandler::create(done))?;
                    }
                }
                Ok(())
            })));
        }
    }

    fn install_ext(&mut self, link: &str) {
        if !self.ext_on {
            self.toast("ext-off");
            return;
        }
        let Some(id) = ext::store_id(link) else {
            self.toast("ext-bad");
            return;
        };
        self.toast("ext-dl");
        let (p, root) = (self.proxy.clone(), self.ext_dir.clone());
        std::thread::spawn(move || {
            let r = ext::fetch(&id, &root).map(|d| (id, d));
            let _ = p.send_event(Ev::ExtFetched(r));
        });
    }

    /// La personne a confirmé sur la barre « Ajouter … ? » : l'extension téléchargée entre dans Plume.
    fn ext_confirm(&mut self) {
        let Some(part) = self.ext_pending.take() else { return };
        let Some(p7) = self.profile7() else {
            let _ = std::fs::remove_dir_all(&part);
            return;
        };
        // the download takes the installed copy's place (WebView2 knows an unpacked extension by its folder)
        let dir = match ext::swap_in(&part) {
            Ok(d) => d,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&part);
                return self.js(&format!("extErr({})", json!(e)));
            }
        };
        self.ext_swap = Some(dir.clone());
        let p = self.proxy.clone();
        let d2 = dir.clone();
        unsafe {
            let res = p7.AddBrowserExtension(
                &HSTRING::from(dir.as_path()),
                &ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |res, e| {
                    let out = match (res, e) {
                        (Ok(()), Some(e)) => {
                            let (mut id, mut name) = (PWSTR::null(), PWSTR::null());
                            e.Id(&mut id)?;
                            e.Name(&mut name)?;
                            Ok((webview2_com::take_pwstr(id), webview2_com::take_pwstr(name), d2))
                        }
                        // (its own words, when it has some: a manifest it cannot read, one made for browsers of before 2024…)
                        (r, _) => Err(i18n::trf("The engine refused this extension. {error}", &[("error", &r.err().map(|e| e.message()).unwrap_or_default())])),
                    };
                    let _ = p.send_event(Ev::ExtAdded(out));
                    Ok(())
                })),
            );
            if let Err(e) = res {
                if let Some(d) = self.ext_swap.take() {
                    ext::swap_back(&d);
                }
                self.js(&format!("extErr({})", json!(i18n::trf("The engine refused this extension. {error}", &[("error", &e.message())]))));
            }
        }
    }

    /// Extension téléchargée mais refusée (barre fermée) : son téléchargement (`<id>.part`) est supprimé ; une
    /// extension installée n'a pas été touchée.
    fn ext_drop(&mut self) {
        if let Some(d) = self.ext_pending.take() {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    fn save_ext_meta(&self) {
        let _ = std::fs::create_dir_all(&self.ext_dir);
        store::write(&self.ext_dir.join("meta.json"), self.ext_meta.to_string().as_bytes());
    }

    /* ---------- DevTools intégrés ---------- */

    fn dev_toggle(&mut self) {
        if self.dev.height() > 0.0 {
            self.dev_close();
        } else if let Some(t) = self.tabs.get(self.active).filter(|t| t.view.is_some()) {
            let id = t.id;
            let core = t.view.as_ref().unwrap().webview();
            self.dev.open(id, &core, &self.proxy);
            self.js("devOpen(true)");
            self.relayout();
            self.push();
        }
    }

    fn dev_close(&mut self) {
        self.dev.close();
        self.js("devOpen(false)");
        self.relayout();
        self.push();
    }

    /// Les DevTools suivent l'onglet actif.
    fn dev_retarget(&mut self) {
        if self.dev.height() <= 0.0 {
            return;
        }
        let id = self.tabs[self.active].id;
        if self.dev.target == id {
            return;
        }
        match self.tabs[self.active].view.as_ref().map(|v| v.webview()) {
            Some(core) => {
                self.dev.open(id, &core, &self.proxy);
                self.js("devReset()");
            }
            None => self.dev_close(),
        }
    }

    fn dev_core(&self) -> Option<ICoreWebView2> {
        self.idx(self.dev.target).and_then(|i| self.tabs[i].view.as_ref()).map(|v| v.webview())
    }

    /* ---------- Événements ---------- */

    fn on_event(&mut self, ev: Ev) {
        // chaque événement est traité dans la fenêtre qu'il concerne
        let ok = match &ev {
            Ev::Ui(w, _) | Ev::Active(w, _) | Ev::Cmd(Who::Win(w), _) | Ev::PopupSize(w, ..) | Ev::Remote(w, _) | Ev::Open(w, ..) => self.focus_win(*w),
            Ev::Page(id, ..) | Ev::FramePage(id, ..) | Ev::PageFs(id, _) | Ev::Cmd(Who::Tab(id), _) => self.focus_tab(*id),
            // (a page kept open in a space that is not shown: only its tab changes, that space stays hidden)
            Ev::Title(id, _)
            | Ev::Url(id, ..)
            | Ev::Loading(id, _)
            | Ev::Way(id, ..)
            | Ev::Fav(id, _)
            | Ev::Nav(id, ..)
            | Ev::Blocked(id, _)
            | Ev::Audio(id, _) => {
                self.focus_tab(*id);
                true
            }
            // (le coup d'œil n'est pas un onglet : il a son propre identifiant)
            Ev::FocusBlock(id, _) => self.focus_tab(*id) || (self.x.peek.is_some() && self.x.peek_id == *id),
            Ev::Dev(m) => self.focus_tab(m.tab()),
            // téléchargement : traité dans la fenêtre de son onglet (boîte « Enregistrer sous », onglet vide), toujours traité
            Ev::Dl(v) => {
                self.focus_dl(v);
                true
            }
            Ev::DlAsk(did) => {
                if let Some(start) = DL_WAIT.with(|m| m.borrow().get(did).map(|w| w.3.clone())) {
                    self.focus_dl(&start);
                }
                true
            }
            _ => true,
        };
        if !ok {
            if let Ev::Page(id, _, body) = &ev {
                self.hidden_page(*id, body);
            }
            return;
        }
        match ev {
            Ev::Ui(_, msg) => self.on_ui(&msg),
            // fenêtre déplacée en tirant son seul onglet : lâchée sur la barre d'une autre fenêtre, elle la rejoint
            Ev::Moving(wid, end) if self.drag_tab == Some(wid) => {
                let me = std::iter::once((self.wid, &self.window, &self.tabs))
                    .chain(self.others.iter().map(|w| (w.wid, &w.window, &w.tabs)))
                    .find(|w| w.0 == wid)
                    .map(|w| (w.1.hwnd(), w.2.first().is_some_and(|t| t.private), w.2.len()));
                let target = me.filter(|m| m.2 == 1).and_then(|(h, private, _)| self.tabs_under_cursor(wid, h, private));
                if end {
                    self.drag_tab = None;
                    self.tab_over(None);
                    if let Some((to, x, y)) = target
                        && self.focus_win(wid)
                        && self.tabs.len() == 1
                    {
                        let id = self.tabs[0].id;
                        self.tab_join(id, to, x, y);
                    }
                } else {
                    // la fenêtre visée passe devant celle qu'on déplace (on voit où l'onglet arrivera), puis
                    // celle-ci revient devant quand la souris s'en va
                    let raise = match (target, self.tab_over) {
                        (Some((to, ..)), prev) if prev != Some(to) => self.win_hwnd(to),
                        (None, Some(_)) => me.map(|m| m.0),
                        _ => None,
                    };
                    if let Some(h) = raise {
                        unsafe {
                            let _ = SetWindowPos(HWND(h as _), Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                        }
                    }
                    self.tab_over(target);
                }
            }
            Ev::Moving(..) => {}
            Ev::NewWin(_) | Ev::PopTitle(..) | Ev::PopClose(_) | Ev::PopUrl(..) => {} // traités dans la boucle (fenêtres popup)
            Ev::Open(_, u, src) => self.open_from(&u, src, How::Front),
            Ev::Media(v) => self.js(&format!("MEDIA({v})")),
            Ev::Upd(v) => {
                let st = v["state"].as_str().unwrap_or("");
                // une vérification qui se termine pendant l'installation (ou après) n'efface pas son état
                let stale = matches!(st, "available" | "latest" | "error") && (self.upd_busy || self.upd["state"] == "ready");
                if !stale {
                    if matches!(st, "ready" | "failed") {
                        self.upd_busy = false;
                    }
                    self.js_all(&format!("UPDS({v})"));
                    self.upd = v;
                }
            }
            Ev::PopupSize(_, w, h) => {
                if let Some(p) = &self.popup {
                    let k = self.ui_scale() * self.scale();
                    let s = self.window.inner_size();
                    let (w, h) = (w.clamp(200.0, 800.0) * k, h.clamp(120.0, 600.0) * k);
                    let right = ((self.popup_anchor + 4.0) * k).min(s.width as f64);
                    let x = (right - w).max(4.0) as i32;
                    let y = ((self.ui_h - 4.0) * k) as i32;
                    let _ = p.set_bounds(Rect { position: PhysicalPosition::new(x, y).into(), size: PhysicalSize::new(w as u32, h as u32).into() });
                }
            }
            Ev::Page(id, uri, body) => self.on_page(id, &uri, &body),
            Ev::FramePage(id, at, uri, body) => self.on_frame(id, at, &uri, &body),
            Ev::Cmd(Who::Tab(id), Cmd::PageFocus) => {
                if self.x.split.is_some_and(|sp| sp.a == id || sp.b == id)
                    && self.tabs.get(self.active).is_some_and(|t| t.id != id)
                    && let Some(i) = self.idx(id)
                {
                    self.active = i;
                    self.tabs[i].last = Instant::now();
                    self.tabs[i].lv = now_ms();
                    self.dev_retarget();
                    self.push();
                }
                self.cmd(Cmd::PageFocus)
            }
            Ev::Cmd(Who::Tab(id), Cmd::Zoom0) => {
                if let Some(i) = self.idx(id) {
                    self.zoom_set(i, None);
                }
            }
            Ev::Cmd(_, c) => self.cmd(c),
            Ev::Tick => {
                recover::settled();
                self.discard_idle();
                self.daily_check();
                self.dl_give_up();
                self.extupd_tick();
                if store::failing() {
                    self.save();
                    self.bar(json!({"k": "disk"}));
                } else if self.bars.iter().any(|b| b["k"] == "disk") {
                    self.bar_act("disk", "");
                }
            }
            Ev::Fall(who, f, age) => self.on_fall(who, f, age),
            Ev::Ending => self.session_ends(),
            // (nobody sees the memory of the tabs while every window is minimized)
            Ev::RamTick if !self.tasks_open && self.window.is_minimized() && self.others.iter().all(|w| w.window.is_minimized()) => {}
            Ev::RamTick => self.poll_procs(),
            Ev::Procs(list) => self.on_procs(list),
            Ev::Power => self.update_power(),
            Ev::Dev(m) => {
                if let Some(js) = self.dev.on_msg(m) {
                    self.js(&js);
                }
            }
            Ev::Active(_, on) => {
                if let Some(v) = self.active_view() {
                    let _ = v.set_memory_usage_level(if on { MemoryUsageLevel::Normal } else { MemoryUsageLevel::Low });
                }
            }
            Ev::Do(f) => f(self),
            Ev::PageFs(id, on) => self.page_fullscreen(id, on),
            Ev::Audio(id, on) => self.on_audio(id, on),
            Ev::FocusBlock(id, u) => self.focus_block(id, &u),
            Ev::Blocked(id, h) => self.count_blocked(id, h),
            Ev::Title(id, t) => {
                let Some(tab) = self.tab_mut(id) else { return };
                tab.title = t.clone();
                let (u, private) = (tab.url.clone(), tab.private);
                // un onglet InPrivate ne change rien à l'historique (même adresse que la dernière visite normale)
                if !private
                    && let Some(h) = self.history.first_mut()
                    && h["u"] == u
                {
                    h["t"] = json!(t);
                }
                if let Some(i) = self.idx(id) {
                    if i == self.active {
                        self.window.set_title(if t.is_empty() { "Plume" } else { &t });
                    }
                    self.push();
                }
            }
            Ev::Url(id, u, same) => {
                if self.moved(id, u, same) {
                    self.save_soon();
                    if self.idx(id).is_some() {
                        self.push();
                    }
                }
            }
            Ev::Loading(id, l) => {
                let Some(t) = self.tab_mut(id) else { return };
                t.loading = l;
                if l {
                    t.new_document();
                } else {
                    self.record_history(id, false);
                }
                if self.idx(id).is_some() {
                    self.push();
                }
            }
            Ev::Way(id, n, starts) => {
                let Some(t) = self.tab_mut(id) else { return };
                if starts {
                    t.way = Some(n);
                } else if t.way.is_some_and(|w| w == n || w == 0) {
                    t.way = None;
                    if self.idx(id).is_some_and(|i| !self.on_screen(i)) {
                        // (a moment later: its picture and what it does when it is ready)
                        let p = self.proxy.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(Duration::from_secs(2));
                            let _ = p.send_event(Ev::Do(Box::new(move |a: &mut App| a.loaded_behind(id))));
                        });
                    }
                }
            }
            Ev::Fav(id, f) => {
                let Some(t) = self.tab_mut(id) else { return };
                t.fav = f.clone();
                // un onglet InPrivate ne change rien au profil normal (historique, favoris)
                let (u, keep) = (t.url.clone(), !t.private);
                for h in self.history.iter_mut().chain(self.bookmarks.iter_mut()).filter(|h| keep && h["u"] == u.as_str()) {
                    h["f"] = json!(f);
                }
                if self.idx(id).is_some() {
                    self.push();
                }
            }
            Ev::Nav(id, b, f) => {
                let Some(t) = self.tab_mut(id) else { return };
                (t.back, t.fwd) = (b, f);
                if self.tabs.get(self.active).is_some_and(|t| t.id == id) {
                    self.push();
                }
            }
            Ev::Dl(v) => {
                let id = v["id"].as_u64();
                let mut started = false;
                match self.downloads.iter_mut().find(|d| d["id"].as_u64() == id) {
                    Some(d) => {
                        for (k, x) in v.as_object().into_iter().flatten() {
                            d[k] = x.clone();
                        }
                    }
                    // une mise à jour d'un téléchargement retiré de la liste n'en recrée pas un sans nom
                    None if v.get("name").is_some() => {
                        self.downloads.insert(0, v.clone());
                        started = true;
                    }
                    None => return,
                }
                if matches!(v["state"].as_str(), Some("done" | "fail")) {
                    self.dl_forget_private();
                    // pages d'onglets fermés gardées pour ce téléchargement : libérées une fois tout terminé
                    let alive: Vec<u32> = self.dl_keep.iter().map(|k| k.1).filter(|t| self.dl_running(*t)).collect();
                    self.dl_keep.retain(|k| alive.contains(&k.1));
                }
                if v["state"] != "run" || v.get("recv").is_none() {
                    self.push();
                }
                self.push_downloads();
                if started {
                    // l'onglet vide d'abord (changer d'onglet referme les petits panneaux), puis la bulle
                    self.dl_tab_cleanup(&v);
                    self.dl_watch(id.unwrap_or(0) as u32);
                    self.js(&format!("dlStarted({},{})", v["name"], v["id"]));
                }
            }
            Ev::DlAsk(did) => self.dl_ask(did),
            Ev::Remote(_, u) => self.remote_open(&u),
            Ev::Imported(r) => {
                let (mut nb, mut nh) = (0, 0);
                for b in r["bookmarks"].as_array().into_iter().flatten() {
                    if !self.bookmarks.iter().any(|x| x["u"] == b["u"]) {
                        self.bookmarks.push(b.clone());
                        nb += 1;
                    }
                }
                marks::gather(&mut self.bookmarks);
                for h in r["history"].as_array().into_iter().flatten() {
                    match self.history.iter_mut().find(|x| x["u"] == h["u"]) {
                        Some(x) => {
                            let c = x["c"].as_u64().unwrap_or(1).max(h["c"].as_u64().unwrap_or(1));
                            x["c"] = json!(c);
                        }
                        None => {
                            self.history.push(h.clone());
                            nh += 1;
                        }
                    }
                }
                self.history.sort_by_key(|h| std::cmp::Reverse(h["n"].as_i64().unwrap_or(0)));
                self.history.truncate(3000);
                self.save();
                self.push();
                self.push_lists();
                self.js(&format!("impDone({})", json!({"b": nb, "h": nh, "errors": r["errors"]})));
            }
            Ev::ExtFetched(r) => match r {
                // téléchargée : Plume montre son nom et les sites auxquels elle aura accès, la personne confirme
                Ok((_, dir)) => {
                    let m = ext::manifest(&dir);
                    let (all, hosts) = guard::ext_hosts(&m);
                    // (the same extension asked again: its new download is already in this folder)
                    if self.ext_pending.as_deref() != Some(dir.as_path()) {
                        self.ext_drop();
                    }
                    self.ext_pending = Some(dir.clone());
                    let i = self.active;
                    if let Some(t) = self.tabs.get_mut(i) {
                        t.info = Some(json!({"k": "ext-ok", "name": ext::manifest_name(&dir, &m), "all": all, "hosts": hosts}));
                    }
                    self.push();
                }
                Err(e) => self.js(&format!("extErr({})", json!(e))),
            },
            Ev::ExtAdded(r) => match r {
                Ok((id, name, dir)) => {
                    if let Some(d) = self.ext_swap.take() {
                        ext::swap_done(&d);
                    }
                    let mut m = ext::manifest_info(&dir);
                    m["dir"] = json!(dir);
                    m["store"] = json!(dir.file_name().map(|f| f.to_string_lossy().into_owned()));
                    let store = str_of(&m["store"]);
                    self.ext_upd.ask.retain(|i| *i != store);
                    m["on"] = self.ext_meta[&id]["on"].clone(); // (as last seen: `Ev::ExtList` tells the change)
                    self.ext_gone.retain(|g| *g != id);
                    self.ext_meta[&id] = m;
                    self.save_ext_meta();
                    self.js(&format!("extAdded({})", json!(name)));
                    self.refresh_exts();
                }
                Err(e) => {
                    if let Some(d) = self.ext_swap.take() {
                        ext::swap_back(&d);
                    }
                    self.js(&format!("extErr({})", json!(e)))
                }
            },
            Ev::ExtList(list) => {
                let first = list.is_some() && !self.ext_seen;
                self.ext_seen |= first;
                let list = list.unwrap_or_default();
                // extensions WebView2 has that meta.json does not know (lost or unreadable file): found again by name
                let reported: Vec<(String, String)> = list.iter().map(|e| (str_of(&e["id"]), str_of(&e["name"]))).collect();
                let ubol_id = str_of(&ubol::load(&self.ext_dir)["id"]);
                if ext::adopt(&mut self.ext_meta, &reported, &self.ext_dir, &ubol_id) {
                    self.save_ext_meta();
                }
                // and those of meta.json that WebView2 does not have (Plume Web's data brought back on another PC)
                if first {
                    let ids: Vec<String> = reported.iter().map(|r| r.0.clone()).collect();
                    self.exts_missing(&ids);
                }
                // seulement les extensions installées par Plume (pas les composants internes d'Edge)
                self.exts = list
                    .into_iter()
                    .filter(|e| self.ext_meta[e["id"].as_str().unwrap_or("")].is_object())
                    .map(|mut e| {
                        let m = &self.ext_meta[e["id"].as_str().unwrap_or("")];
                        if m["dir"].is_string() && m.get("side").is_none() {
                            e["side"] = ext::manifest_info(std::path::Path::new(m["dir"].as_str().unwrap_or("")))["side"].clone();
                        }
                        for k in ["icon", "popup", "options", "store", "side", "auto"] {
                            e[k] = m[k].clone();
                        }
                        e
                    })
                    .collect();
                // one switch for every profile: what changed here is kept for the containers, which follow
                let is = |m: &Value| m["on"] != false;
                let turned: Vec<String> =
                    self.exts.iter().map(|e| (str_of(&e["id"]), is(e))).filter(|(id, on)| is(&self.ext_meta[id.as_str()]) != *on).map(|(id, _)| id).collect();
                if !turned.is_empty() {
                    for id in &turned {
                        let on = is(&self.ext_meta[id.as_str()]);
                        self.ext_meta[id.as_str()]["on"] = json!(!on);
                    }
                    self.save_ext_meta();
                    self.conts_follow(&turned);
                }
                self.push_exts();
                self.push();
            }
        }
    }

    /// The page of the tab `id` shows the address `u` (`same`: without a new document, history.pushState). False:
    /// nothing changed.
    fn moved(&mut self, id: u32, u: String, same: bool) -> bool {
        // page « nouvel onglet » interne de Chromium → onglet vide de Plume
        let u = if u.starts_with("chrome-search://") || u.starts_with("edge://newtab") { String::new() } else { u };
        let Some(t) = self.tab_mut(id) else { return false };
        // la barre dit toujours ce qui est affiché, about:blank compris (une page qui ouvre une fenêtre
        // peut la renvoyer vers about:blank et y écrire). Seule exception : la page de blocage du mode
        // focus, que Plume affiche lui-même à la place du site en pause.
        let u = match &t.focus_url {
            Some(f) if u == "about:blank" => f.clone(),
            _ => {
                t.focus_url = None;
                u
            }
        };
        let shown = std::mem::replace(&mut t.shown, u.clone());
        if t.committed && u == shown {
            return false; // même document (fin de navigation)
        }
        // a view of the same page (its address differs by more than what follows #): a visit of its own
        let page = |u: &str| u.split('#').next().unwrap_or("").to_string();
        let visit = same && t.committed && !t.loading && t.focus_url.is_none() && page(&u) != page(&shown);
        let from = if shown.is_empty() { t.url.clone() } else { shown };
        // (a link that only gives a file may announce its address too: `opener` tells it from a page)
        let asked = t.committed && u == t.url;
        t.committed = true;
        // un document s'affiche (site, PDF, image) : l'onglet n'est plus un simple lien de téléchargement
        if !asked && !u.is_empty() && u != "about:blank" {
            t.opener = 0;
        }
        t.si_moved(&u);
        if host_of(&u) != host_of(&from) {
            t.fav.clear();
            // « Enregistrer le mot de passe ? » survit une minute aux redirections qui suivent une
            // connexion (accounts.google.com → mail.google.com, login.site → app.site…) ; les autres
            // barres ne concernent que la page qu'on quitte
            let save = t.info.as_ref().is_some_and(|x| x["k"] == "save");
            let fresh = t.pend_pw.as_ref().is_some_and(|p| now_ms().saturating_sub(p["t"].as_u64().unwrap_or(0)) < 60_000);
            if !(save && fresh) {
                if save {
                    t.forget_pw(); // trop tard : ne sera pas enregistré en douce au prochain déverrouillage
                }
                t.info = None;
            }
            t.tint = None;
            if t.audio == 2 {
                t.audio = 0;
            }
        }
        // Chrome Web Store (son propre site, pas une adresse qui le contient) : proposer d'ajouter l'extension
        if let Some(sid) = guard::store_page_id(&u) {
            t.info = Some(json!({"k": "store", "id": sid}));
        }
        t.url = u.clone();
        let (private, c) = (t.private, t.cont);
        if !private {
            self.note_visit(c, &u);
        }
        self.zoom_apply(id);
        if visit {
            self.record_history(id, true);
        }
        true
    }

    /// Messages des pages web (script page.js). L'origine vient de WebView2, pas de la page. La page peut envoyer
    /// n'importe quoi (page.js tourne dans son propre monde) : ce qui agit au-delà de la page elle-même n'est accepté
    /// que juste après une vraie action de la personne dans cette page (clic, touche), vérifiée par Plume.
    fn on_page(&mut self, id: u32, uri: &str, body: &str) {
        let Some(i) = self.idx(id) else { return };
        let v: Value = serde_json::from_str(body).unwrap_or_default();
        let gated = match v["c"].as_str().unwrap_or("") {
            "pw-get" | "open-bg" | "peek" | "gesture" | "focus-close" | "focus-more" => true,
            // se protéger de la mise en veille : seulement après une action de la personne ; en sortir, toujours
            "form" | "call" => v["on"] == true,
            _ => false,
        };
        if gated {
            self.with_gesture(i, uri.to_string(), v);
        } else {
            self.on_page_cmd(i, uri, &v, false);
        }
    }

    /// A page kept open in a space that is not shown only says what is over in it: a form sent, a call, a video or a
    /// reading that ended.
    fn hidden_page(&mut self, id: u32, body: &str) {
        let v: Value = serde_json::from_str(body).unwrap_or_default();
        let Some(t) = self.tab_mut(id).filter(|_| v["on"] == false) else { return };
        match v["c"].as_str().unwrap_or("") {
            "form" => t.dirty = false,
            "call" => t.call = false,
            "pip" => t.pip = false,
            "speak" => t.speaking = false,
            _ => {}
        }
    }

    /// Vérifie que la page vient d'être utilisée par la personne (activation d'un vrai clic ou d'une vraie touche,
    /// lue par Plume dans un monde isolé où la page ne peut rien changer), puis traite le message avec ce résultat.
    fn with_gesture(&mut self, i: usize, uri: String, v: Value) {
        let (id, nav) = (self.tabs[i].id, self.tabs[i].nav);
        let Some(core) = self.tabs[i].view.as_ref().map(|w| w.webview()) else { return };
        // une page qui envoie sans arrêt ne fait pas travailler Plume sans fin
        if !self.rate.allow(id.wrapping_add(1 << 31), 30, Duration::from_secs(10)) {
            return;
        }
        let p = self.proxy.clone();
        unsafe {
            site07::user_active(&core, move |on| {
                let _ = p.send_event(Ev::Do(Box::new(move |app: &mut App| {
                    if app.focus_tab(id)
                        && let Some(i) = app.idx(id)
                        && app.tabs[i].nav == nav
                    {
                        app.on_page_cmd(i, &uri, &v, on);
                    }
                })));
            });
        }
    }

    /// Messages des cadres de la page (frames.rs) : leurs propres mots de passe seulement, pour l'origine de leur
    /// document (donnée par WebView2). Plume ne peut pas lire, comme pour la page, si la personne vient d'agir dans CE
    /// cadre : rien n'y est rempli sans qu'elle choisisse le compte dans la barre.
    fn on_frame(&mut self, id: u32, at: frames::FrameAt, uri: &str, body: &str) {
        let Some(i) = self.idx(id) else { return };
        let v: Value = serde_json::from_str(body).unwrap_or_default();
        let web = uri.starts_with("https://") || uri.starts_with("http://");
        if !web || self.tabs[i].private || !frames::accepted(&v) || !self.rate.allow(id.wrapping_add(1 << 30), 30, Duration::from_secs(10)) {
            return;
        }
        if v["c"] == "pw-get" {
            self.pw_request(i, uri, false, Some(at));
        } else if frames::may_offer(self.tabs[i].info.as_ref(), &import::host_of(uri)) && self.pw_offer_save(i, uri, &v, Some(at)) && i == self.active {
            self.push();
        }
    }

    /// Identifiants tapés dans la page (ou dans un de ses cadres) : gardés dans l'onglet, la barre propose de les
    /// enregistrer pour l'hôte de ce document. `false` : rien à proposer.
    fn pw_offer_save(&mut self, i: usize, uri: &str, v: &Value, frame: Option<frames::FrameAt>) -> bool {
        let host = import::host_of(uri);
        let (u, p) = (str_of(&v["u"]), str_of(&v["p"]));
        if p.is_empty() || p.len() > 512 || u.len() > 512 || strs(&self.cfg["never"]).contains(&host) {
            return false;
        }
        let scheme = if uri.starts_with("https://") { "https" } else { "http" };
        let (mut upd, mut u) = (false, u);
        let mut login = json!({"o": host, "s": scheme, "u": u, "p": p, "t": now_ms()});
        if self.vault.unlocked() {
            match vault::typed(&self.vault.items, &login) {
                vault::Typed::Known => return false,
                vault::Typed::Update(name) => {
                    login["u"] = json!(name);
                    (upd, u) = (true, name);
                }
                vault::Typed::New => {}
            }
        }
        // gardé dans l'onglet : « Enregistrer » sur la barre de cet onglet enregistre ces identifiants-là
        self.tabs[i].forget_pw();
        self.tabs[i].pend_pw = Some(login);
        let mut bar = json!({"k": "save", "host": host, "u": u, "upd": upd});
        if let Some(f) = frame {
            bar["frame"] = f.json();
            bar["url"] = json!(uri);
        }
        self.tabs[i].info = Some(bar);
        true
    }

    /// `trusted` : la personne vient d'agir dans cette page (voir with_gesture).
    fn on_page_cmd(&mut self, i: usize, uri: &str, v: &Value, trusted: bool) {
        let web = uri.starts_with("https://") || uri.starts_with("http://");
        match v["c"].as_str().unwrap_or("") {
            "pw-get" if web && !self.tabs[i].private => self.pw_request(i, uri, trusted, None),
            "pw-save" if web && !self.tabs[i].private => {
                if !self.pw_offer_save(i, uri, v, None) {
                    return;
                }
            }
            // réglages du mode lecture (boutons A−, A+, Thème) : une taille et un thème, rien d'autre
            "reader-pref" => {
                if let Some((size, theme)) = guard::reader_pref(v) {
                    self.cfg["readerSize"] = json!(size);
                    self.cfg["readerTheme"] = json!(theme);
                }
            }
            "speak" => self.tabs[i].speaking = v["on"] == true,
            "form" => {
                self.tabs[i].dirty = v["on"] == true && trusted;
                return;
            }
            "call" => {
                self.tabs[i].call = v["on"] == true && trusted;
                return;
            }
            other => {
                let c = other.to_string();
                self.on_page07(i, &c, v, trusted);
                return;
            }
        }
        if i == self.active {
            self.push();
        }
    }

    fn on_ui(&mut self, msg: &str) {
        let v: Value = serde_json::from_str(msg).unwrap_or_default();
        let id = v["id"].as_u64().unwrap_or(0) as u32;
        let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
        match v["c"].as_str().unwrap_or("") {
            "bar" => self.bar_act(&s("k"), &s("a")),
            "ready" => {
                self.ui_ready = true;
                self.relayout();
                self.push();
                self.push_lists();
                self.push_exts();
                self.ubol_tick();
                if !self.upd.is_null() {
                    self.js(&format!("UPDS({})", self.upd));
                }
                if self.blank() {
                    self.js("focusBar()");
                }
            }
            "update-check" => self.update_check(v["auto"] == true),
            // --- Performance (0.7) ---
            "tasks" => {
                self.tasks_open = v["open"] == true;
                self.poller();
                if self.tasks_open {
                    self.poll_procs();
                }
            }
            "proc-end" => {
                let pid = v["pid"].as_u64().unwrap_or(0) as u32;
                // jamais le processus principal de WebView2, le GPU ni Plume lui-même
                let ok = self
                    .procs
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|p| p["pid"] == pid && (p["kind"] == "renderer" || p["kind"] == "utility") && p["ui"] != true);
                if ok && perf::kill(pid) {
                    self.poll_procs();
                }
            }
            "tab-unload" => {
                if let Some(i) = self.idx(id).filter(|i| *i != self.active && !self.dl_running(id)) {
                    let t = &mut self.tabs[i];
                    t.view = None;
                    t.still();
                    self.push();
                    self.poll_procs();
                }
            }
            "lite-set" => {
                let bit = match s("k").as_str() {
                    "js" => adblock::LITE_JS,
                    "img" => adblock::LITE_IMG,
                    "font" => adblock::LITE_FONT,
                    _ => adblock::LITE_AUTO,
                };
                self.lite_set(bit, v["on"] == true);
            }
            "lite-rm" => {
                if let Some(m) = self.cfg["liteSites"].as_object_mut() {
                    m.remove(&s("host"));
                }
                self.sync_lite();
                self.push_page_cfg();
                self.save();
                self.push();
            }
            "stats-get" => self.push_stats(),
            "stats-reset" => {
                self.stats = json!({"days": {}});
                self.stats_dirty = true;
                self.save();
                self.push_stats();
            }
            "nosleep" => {
                if let Some(i) = self.idx(id) {
                    let h = import::host_of(&self.tabs[i].url);
                    if !h.is_empty() {
                        self.toggle_list("sleepList", &h);
                    }
                }
            }
            "update-install" => self.update_install(),
            "update-restart" => self.update_restart(),
            "go" if v["drop"] == true => {
                // lien lâché par la personne sur la page de démarrage d'un onglet vide
                let u = s("u").trim().to_string();
                if guard::may_open(&u, guard::Src::Drop) {
                    self.go(&u);
                }
            }
            "go" => self.go(&s("u")),
            "search" => self.search_for(&s("q")),
            "site-search" => self.site_search(),
            "new" => self.cmd(Cmd::NewTab),
            "private" => self.cmd(Cmd::Private),
            "window" => self.cmd(Cmd::NewWindow),
            // déplacer un onglet dans une nouvelle fenêtre (menu de l'onglet, ou onglet lâché hors de la bande : tear)
            "tab-window" => {
                let tear = v["tear"] == true;
                let mut joined = false;
                if tear {
                    // lâché sur la barre d'onglets d'une autre fenêtre : il la rejoint
                    let private = self.idx(id).is_some_and(|i| self.tabs[i].private);
                    let target = self.tabs_under_cursor(self.wid, 0, private);
                    self.tab_over(None);
                    if let Some((to, x, y)) = target {
                        joined = self.tab_join(id, to, x, y);
                    }
                }
                if joined {
                } else if let Some(i) = self.idx(id).filter(|_| self.tabs.len() > 1) {
                    let pos = if tear { self.tear_pos() } else { None };
                    self.unsplit_from(id);
                    let t = self.tabs.remove(i);
                    if let Some(v) = &t.view {
                        let _ = v.set_visible(false);
                    }
                    let private = t.private;
                    let a = if i < self.active { self.active - 1 } else { self.active.min(self.tabs.len() - 1) };
                    self.active = usize::MAX;
                    self.activate(a);
                    self.want_window.push(WinReq { url: None, private, tab: Some(t), restore: vec![], active: 0, pos, space: 0 });
                }
            }
            // onglet glissé hors de sa bande : la fenêtre sous la souris montre où il arriverait
            "tab-over" => {
                let target = if v["end"] == true {
                    None
                } else {
                    let private = self.idx(id).is_some_and(|i| self.tabs[i].private);
                    self.tabs_under_cursor(self.wid, 0, private)
                };
                self.tab_over(target);
            }
            "media-probe" | "media-install" => {
                let (u, p, install) = (s("u"), self.proxy.clone(), v["c"] == "media-install");
                if !install && !media::have_ytdlp() {
                    self.js(&format!("MEDIA({})", json!({"state": "need", "url": u})));
                } else {
                    std::thread::spawn(move || {
                        let r = if install { media::install(true, &p) } else { Ok(()) }.and_then(|_| media::probe(&u));
                        let _ = p.send_event(Ev::Media(match r {
                            Ok(info) => json!({"state": "info", "info": info, "url": u}),
                            Err(e) => json!({"state": "error", "msg": e, "url": u}),
                        }));
                        // mise à jour de yt-dlp (au plus une fois par jour) après l'analyse : lancée en même temps,
                        // elle la ralentissait (deux yt-dlp qui se décompressent, l'exécutable remplacé en route)
                        media::self_update();
                        media::renew();
                    });
                }
            }
            "media-get" => {
                media::start(s("u"), s("kind"), s("fmt"), v["h"].as_u64().unwrap_or(0), s("title"), self.private_win, self.proxy.clone());
            }
            // ouvert depuis l'interface (favori, historique, menu) ou lien lâché sur la barre d'onglets
            "open" => {
                let how = match v["how"].as_str() {
                    Some("behind") => How::Behind,
                    Some("window") => How::Window,
                    _ => How::Front,
                };
                self.open_from(&s("u"), if v["drop"] == true { guard::Src::Drop } else { guard::Src::Typed }, how)
            }
            // the address bar has the keyboard, or has it no more (its menu, menus.rs)
            "bar-in" => menus::BAR.store(if v["v"] == true { self.wid } else { 0 }, Ordering::Relaxed),
            // a folder of favorites: the first in front, the others behind
            "open-all" => {
                let p = self.tabs.get(self.active).is_some_and(|t| t.private) || self.private_win;
                let l: Vec<String> =
                    v["l"].as_array().into_iter().flatten().map(|u| self.to_url(&str_of(u))).filter(|u| guard::may_open(u, guard::Src::Typed)).collect();
                for (i, u) in l.into_iter().take(25).enumerate() {
                    self.new_tab(Some(u), i == 0, p);
                }
            }
            "close" => {
                if let Some(i) = self.idx(id) {
                    self.close_tab(i)
                }
            }
            "act" => {
                if let Some(i) = self.idx(id)
                    && i != self.active
                {
                    self.activate(i)
                }
            }
            "move" => {
                let to = v["to"].as_u64().unwrap_or(0) as usize;
                if let Some(i) = self.idx(id) {
                    let aid = self.tabs[self.active].id;
                    let t = self.tabs.remove(i);
                    self.tabs.insert(to.min(self.tabs.len()), t);
                    self.active = self.idx(aid).unwrap_or(0);
                    // déposé au milieu d'un groupe → rejoint ce groupe ; sinon le quitte
                    let pos = self.idx(id).unwrap_or(0);
                    let nb = |o: Option<&Tab>| o.map_or(0, |t| t.group);
                    let (a, b) = (nb(pos.checked_sub(1).and_then(|p| self.tabs.get(p))), nb(self.tabs.get(pos + 1)));
                    self.tabs[pos].group = if a == b {
                        a
                    } else if self.tabs[pos].group == a || self.tabs[pos].group == b {
                        self.tabs[pos].group
                    } else {
                        0
                    };
                    self.order_pins();
                    self.gc_groups();
                    self.push();
                }
            }
            // épingler / détacher un onglet
            "pin" => {
                if let Some(i) = self.idx(id) {
                    let t = &mut self.tabs[i];
                    t.pinned = !t.pinned;
                    t.group = 0;
                    let pinned = t.pinned;
                    let aid = self.tabs[self.active].id;
                    let t = self.tabs.remove(i);
                    // épinglé → à la fin des épinglés ; détaché → juste après eux
                    let pins = self.tabs.iter().filter(|t| t.pinned).count();
                    self.tabs.insert(if pinned { pins } else { pins.min(self.tabs.len()) }, t);
                    self.active = self.idx(aid).unwrap_or(0);
                    self.gc_groups();
                    self.save();
                    self.push();
                }
            }
            "dup" => {
                if let Some(i) = self.idx(id) {
                    let (u, p, cont) = (self.tabs[i].url.clone(), self.tabs[i].private, self.tabs[i].cont);
                    if !u.is_empty() {
                        // (the copy comes next to `i`: the page in front is put away first, `activate` only knows `active`)
                        let a = self.active;
                        if a != i {
                            self.unsplit();
                            self.auto_pip(a);
                            self.sleep(a);
                        }
                        self.active = i;
                        self.open_cont = Some(cont);
                        self.new_tab(Some(u), true, p);
                    }
                }
            }
            "close-others" | "close-right" => {
                if let Some(i) = self.idx(id) {
                    self.activate(i); // (first: it hides the page in front, which may be a tab that stays)
                    let right = v["c"] == "close-right";
                    // (pinned tabs stay, as in Chrome)
                    let keep: Vec<u32> = self.tabs.iter().enumerate().filter(|(k, t)| *k == i || (right && *k < i) || t.pinned).map(|(_, t)| t.id).collect();
                    self.drop_tabs(|t| !keep.contains(&t.id));
                    self.active = usize::MAX;
                    self.gc_groups();
                    let a = self.idx(id).unwrap_or(0);
                    self.activate(a);
                }
            }
            "reload-tab" => {
                if let Some(v) = self.idx(id).and_then(|i| self.tabs[i].view.as_ref()) {
                    let _ = v.reload();
                }
            }
            "grp-new" => {
                if let Some(i) = self.idx(id) {
                    let gid = self.groups.iter().filter_map(|g| g["id"].as_u64()).max().unwrap_or(0) as u32 + 1;
                    const COLORS: [&str; 8] = ["blue", "purple", "pink", "red", "orange", "yellow", "green", "teal"];
                    self.groups.push(json!({"id": gid, "name": "", "color": COLORS[(gid as usize - 1) % 8], "col": false}));
                    self.tabs[i].group = gid;
                    self.regroup(i);
                    self.gc_groups();
                    self.push();
                    self.js(&format!("renameGroup({gid})"));
                }
            }
            "grp-add" => {
                if let Some(i) = self.idx(id) {
                    self.tabs[i].group = v["g"].as_u64().unwrap_or(0) as u32;
                    self.regroup(i);
                    self.gc_groups();
                    self.push();
                }
            }
            "grp-set" => {
                let g = v["g"].as_u64();
                if let Some(gr) = self.groups.iter_mut().find(|x| x["id"].as_u64() == g) {
                    for k in ["name", "color", "col"] {
                        if !v[k].is_null() {
                            gr[k] = v[k].clone();
                        }
                    }
                }
                self.save();
                self.push();
            }
            "grp-ungroup" | "grp-close" => {
                let g = v["g"].as_u64().unwrap_or(0) as u32;
                if v["c"] == "grp-close" {
                    let aid = self.tabs[self.active].id;
                    let closing_active = self.tabs[self.active].group == g;
                    self.drop_tabs(|t| t.group == g);
                    if self.tabs.is_empty() {
                        self.gc_groups();
                        if !self.show_stash() {
                            let p = self.private_win;
                            self.new_tab(None, true, p);
                        }
                        return;
                    }
                    self.active = usize::MAX;
                    let a = if closing_active { 0 } else { self.idx(aid).unwrap_or(0) };
                    self.activate(a);
                } else {
                    for t in self.tabs.iter_mut().filter(|t| t.group == g) {
                        t.group = 0;
                    }
                }
                self.gc_groups();
                self.push();
            }
            "back" => unsafe {
                if let Some(c) = self.core() {
                    let _ = c.GoBack();
                }
            },
            "fwd" => unsafe {
                if let Some(c) = self.core() {
                    let _ = c.GoForward();
                }
            },
            "reload" => {
                if let Some(w) = self.active_view() {
                    let _ = w.reload();
                }
            }
            "stop" => unsafe {
                if let Some(c) = self.core() {
                    let _ = c.Stop();
                }
            },
            "drag" => {
                // seul onglet tiré hors de sa bande : la fenêtre suit la souris, et peut rejoindre une autre fenêtre
                self.drag_tab = (v["tab"] == true).then_some(self.wid);
                let _ = self.window.drag_window();
            }
            "max" => {
                self.window.set_maximized(!self.window.is_maximized());
                self.push();
            }
            "min" => self.window.set_minimized(true),
            "quit" => self.close_window(),
            "resize" => {
                let d = match v["d"].as_str().unwrap_or("n") {
                    "nw" => ResizeDirection::NorthWest,
                    "ne" => ResizeDirection::NorthEast,
                    _ => ResizeDirection::North,
                };
                let _ = self.window.drag_resize_window(d);
            }
            "ov" => self.set_overlay(v["v"].as_bool().unwrap_or(false), v["f"].as_bool().unwrap_or(false)),
            "h" => {
                self.ui_h = v["h"].as_f64().unwrap_or(84.0).clamp(30.0, 300.0);
                self.side_w = v["w"].as_f64().unwrap_or(0.0).clamp(0.0, 600.0);
                if let Some(d) = v["dh"].as_f64() {
                    self.dev.set_height(d);
                }
                self.relayout();
            }
            "star" => self.toggle_star(),
            "bmdel" => {
                let (u, sp) = (s("u"), self.bm_space());
                self.bookmarks.retain(|b| b["u"] != u.as_str() || !marks::here(b, sp));
                self.save();
                self.push();
            }
            "bm-add" | "bm-set" | "bm-move" | "bm-fold" | "bm-del" | "bm-put" => self.on_ui_marks(&s("c"), &v),
            "bm-export" => self.bm_export(),
            "bm-import" => self.bm_import(),
            "bmbar" => self.cmd(Cmd::BmBar),
            "reopen" => self.cmd(Cmd::Reopen),
            "dev" => self.cmd(Cmd::Dev),
            "zoom" => {
                self.zoom_step(v["d"].as_f64().unwrap_or(0.0));
            }
            "print" => {
                if let Some(w) = self.active_view() {
                    let _ = w.print();
                }
            }
            "histdel" => {
                self.history.clear();
                store::forget_backup();
                self.save();
                self.push_lists();
            }
            // the interface only knows the latest pages (push_lists): the others are searched here
            "hist-find" => {
                let q = s("q").to_lowercase();
                let hist: Vec<&Value> = self.history.iter().filter(|h| hist_has(h, &q)).take(400).collect();
                self.js(&format!("HFOUND({})", json!({"q": v["q"], "hist": hist})));
            }
            "histrm" => {
                let u = s("u");
                self.history.retain(|h| h["u"] != u.as_str());
                store::forget_backup();
                self.save();
                self.push_lists();
            }
            "clear" => self.clear_everything(),
            // --- fonctions de page ---
            "reader" => self.reader(),
            "speak" => {
                let r = self.cfg["ttsRate"].as_f64().unwrap_or(1.0);
                self.eval_tab(self.active, &format!("window.__plume&&__plume.speak({r})"));
            }
            "translate" => {
                let u = self.tabs[self.active].url.clone();
                if u.starts_with("http") && !u.contains("translate.goog") {
                    // (Google Translate's code for Simplified Chinese is zh-CN)
                    let tl = if self.lang() == "zh" { "zh-CN" } else { self.lang() };
                    let enc: String = u
                        .bytes()
                        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
                        .collect();
                    self.go(&format!("https://translate.google.com/translate?sl=auto&tl={tl}&u={enc}"));
                }
            }
            "dark-site" => {
                let h = import::host_of(&self.tabs[self.active].url);
                if !h.is_empty() {
                    let key = if self.cfg["darkAll"] == true { "light" } else { "dark" };
                    self.toggle_list(key, &h);
                }
            }
            "ab-site" => {
                let h = import::host_of(&self.tabs[self.active].url);
                if !h.is_empty() {
                    // uBlock Origin Lite follows the shield on this site, then the page reloads (ubol.rs)
                    self.ubol_run.reload = Some(self.tabs[self.active].id);
                    self.toggle_list("allow", &h);
                    if self.ubol_run.reload.take().is_some()
                        && let Some(w) = self.active_view()
                    {
                        let _ = w.reload();
                    }
                }
            }
            // --- barre d'info (mots de passe, Web Store) ---
            "info" => {
                let i = self.active;
                let info = self.tabs[i].info.take().unwrap_or_default();
                match s("a").as_str() {
                    "save" => {
                        if self.vault.unlocked() {
                            self.save_pending(i, &str_of(&info["host"]));
                            self.sync_pw_hosts();
                        } else {
                            // garde la barre jusqu'au déverrouillage, qui l'enregistre (after_unlock)
                            self.forget_ask();
                            let mut info = info;
                            info["ask"] = json!(true);
                            self.tabs[i].info = Some(info);
                            self.js(if self.vault.exists() { "openUnlock(true)" } else { "openPanel('set','pw')" });
                        }
                    }
                    "never" => {
                        self.tabs[i].forget_pw();
                        if let Some(h) = info["host"].as_str() {
                            let h = h.to_string();
                            self.toggle_list("never", &h);
                        }
                    }
                    "unlock" => {
                        self.tabs[i].info = Some(info);
                        self.js("openUnlock()");
                    }
                    // compte choisi par la personne dans la barre : pour le document qui l'a demandé seulement
                    "fill" => {
                        let k = v["i"].as_u64().unwrap_or(0) as usize;
                        let pick = info["ids"].get(k).and_then(|x| x.as_u64()).and_then(|x| self.vault.items.get(x as usize)).cloned();
                        if let Some(x) = pick
                            && info["nav"].as_u64() == Some(self.tabs[i].nav)
                        {
                            let url = str_of(&info["url"]);
                            match frames::FrameAt::of(&info["frame"]) {
                                // demandé par un cadre : dans ce cadre, s'il montre toujours le même document
                                Some(at) => {
                                    if at.alive_in(self.tabs[i].id) {
                                        self.fill(i, &x, Some((at, &url)));
                                    }
                                }
                                None => {
                                    if self.tabs[i].url == url {
                                        self.fill(i, &x, None);
                                    }
                                }
                            }
                        }
                    }
                    "store" => self.install_ext(&str_of(&info["id"])),
                    // extension téléchargée, nom et accès montrés : la personne confirme
                    "ext-ok" => self.ext_confirm(),
                    "reload" => match info["k"].as_str() {
                        // its process stopped, or the engine did not make its view (engine.rs)
                        Some("crash") => self.revive(i),
                        Some("noview") => self.activate(i),
                        Some("hung") => self.stop_page(self.tabs[i].id),
                        _ => {
                            if let Some(w) = &self.tabs[i].view {
                                let _ = w.reload();
                            }
                        }
                    },
                    // mot de passe solide proposé sur un formulaire d'inscription (#22)
                    "gen" => self.eval_tab(i, &format!("window.__plume&&__plume.fillNew&&__plume.fillNew({})", info["pw"])),
                    "ext-enable" => {
                        self.cfg["ext"] = json!(true);
                        self.restart();
                    }
                    _ => {
                        self.tabs[i].forget_pw();
                        self.ext_drop();
                    }
                }
                self.push();
            }
            // --- coffre ---
            "vault-create" => {
                let first = !self.vault.unlocked();
                let r = self.vault.create(&s("pw"));
                if r.is_ok() {
                    // (a new master password: the tab notes are sealed again with the new key)
                    if self.notes.is_some() {
                        self.save_notes();
                    }
                    let _ = std::fs::remove_file(self.vault.hello_path()); // nouvelle clé : l'ancienne protection Hello ne vaut plus
                    self.cfg["hello"] = json!(false);
                }
                // un coffre existe déjà (créé dans une autre fenêtre) : le formulaire laisse place au déverrouillage
                let r =
                    r.map_err(|e| if e == "exists" { i18n::tr("A password vault already exists: unlock it with its master password.").to_string() } else { e });
                self.js(&format!("vaultRes({})", json!({"ok": r.is_ok(), "err": r.err()})));
                if self.vault.unlocked() {
                    self.after_unlock(first);
                }
                self.push_vault();
                self.push();
            }
            "vault-unlock" => {
                let r = self.vault.unlock(&s("pw"));
                self.js(&format!("vaultRes({})", json!({"ok": r.is_ok(), "err": r.as_ref().err()})));
                if r.is_ok() {
                    self.after_unlock(v["save"] == true);
                }
                self.push_vault();
                self.push();
            }
            "vault-lock" => self.lock_vault(),
            "vault-list" => self.js(&self.vault_js()),
            // a login of the list is named by its place and by what it is: a list that is not up to date is sent again,
            // and nothing else is done
            "vault-reveal" => match vault::at(&self.vault.items, &v) {
                Some(k) => {
                    self.pw_used = Instant::now();
                    self.js(&format!("R({k},{})", self.vault.items[k]["p"]));
                }
                None => self.push_vault(),
            },
            "vault-copy" => match vault::at(&self.vault.items, &v) {
                Some(k) => {
                    self.pw_used = Instant::now();
                    let mut p = str_of(&self.vault.items[k]["p"]);
                    // (refused by Windows: the password copied before may still be there, and still has to leave)
                    if let Some(n) = self.copy(clip::TEXT, clip::wide(&p), true) {
                        self.copied = Some(n);
                        self.uncopy_later(30);
                        self.toast("copied"); // (it says these 30 seconds)
                    }
                    zeroize::Zeroize::zeroize(&mut p);
                }
                None => self.push_vault(),
            },
            "vault-del" => {
                if let Some(k) = vault::at(&self.vault.items, &v) {
                    vault::wipe(&mut self.vault.items.remove(k));
                    self.drop_choices();
                    self.vault_save();
                    self.sync_pw_hosts();
                }
                self.push_vault();
                self.push_all();
            }
            // the other "Copy" buttons: `ok` and `ko` are what the interface then says (the arguments of its `toast`)
            "copy" | "copy-qr" => {
                let ok = if v["t"].is_string() {
                    self.copy(clip::TEXT, clip::wide(&s("t")), v["secret"] == true).is_some()
                } else {
                    let n = |k: &str| v[k].as_u64().unwrap_or(0) as usize;
                    clip::qr_dib(n("n"), n("k"), v["m"].as_str().unwrap_or("")).is_some_and(|d| self.copy(clip::DIB, d, false).is_some())
                };
                let say = &v[if ok { "ok" } else { "ko" }];
                if say.is_array() {
                    self.js(&format!("toast(...{say})"));
                }
            }
            "vault-add" => {
                if self.vault.unlocked() {
                    let host = import::host_of(&s("o"));
                    let scheme = if s("o").trim().to_ascii_lowercase().starts_with("http://") { "http" } else { "https" };
                    if !host.is_empty() && !s("p").is_empty() {
                        self.vault.upsert(json!({"o": host, "s": scheme, "u": s("u"), "p": s("p"), "t": now_ms()}));
                        self.vault_save();
                        self.pw_hibp_one(&s("p"));
                        self.sync_pw_hosts();
                    }
                }
                self.push_vault();
                self.push();
            }
            "vault-reset" => {
                let _ = self.vault.delete();
                let _ = std::fs::remove_file(self.vault.hello_path());
                self.notes_reset();
                self.cfg["hello"] = json!(false);
                self.pw_hosts.clear();
                self.drop_choices();
                self.save();
                self.push_vault();
                self.push_all();
            }
            "pw-csv" => self.import_csv(),
            // --- import ---
            "imp-detect" => {
                // vraies icônes, lues dans l'exécutable de chaque navigateur installé
                let mut l = import::detect();
                for x in &mut l {
                    if let Some(icon) = bicon::exe_for(x["browser"].as_str().unwrap_or("")).and_then(|e| bicon::data_uri(&e, 64)) {
                        x["icon"] = json!(icon);
                    }
                }
                self.js(&format!("IMPL({})", Value::Array(l)));
            }
            "imp-run" => {
                let all = import::detect();
                let ids: Vec<u64> = v["ids"].as_array().into_iter().flatten().filter_map(|x| x.as_u64()).collect();
                let srcs: Vec<Value> = all.into_iter().filter(|x| x["id"].as_u64().is_some_and(|i| ids.contains(&i))).collect();
                let (h, b, p) = (v["h"] != false, v["b"] != false, self.proxy.clone());
                std::thread::spawn(move || {
                    let r = import::run(&srcs, h, b);
                    let _ = p.send_event(Ev::Imported(r));
                });
            }
            // --- extensions ---
            "ext-list" => self.refresh_exts(),
            "ubol-seen" => self.ubol_seen(),
            "ext-check" => self.extupd_check(),
            "ext-install" => self.install_ext(&s("id")),
            "ext-toggle" => self.with_ext(s("id"), "enable", v["on"] == true),
            "ext-remove" => {
                let eid = s("id");
                if let Some(d) = self.ext_meta[&eid]["dir"].as_str() {
                    let d = PathBuf::from(d);
                    // le dossier est supprimé au prochain démarrage s'il est encore utilisé
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_secs(2));
                        let _ = std::fs::remove_dir_all(d);
                    });
                }
                if let Some(m) = self.ext_meta.as_object_mut() {
                    m.remove(&eid);
                }
                self.save_ext_meta();
                self.ext_gone.push(eid.clone());
                self.conts_follow(std::slice::from_ref(&eid));
                self.with_ext(eid, "remove", false);
            }
            "ext-open" => {
                let (eid, page) = (s("id"), s("page"));
                if page.is_empty() {
                    return;
                }
                let url = format!("chrome-extension://{eid}/{page}");
                match s("how").as_str() {
                    "popup" => {
                        if self.popup.is_some() && self.popup_ext == eid {
                            self.popup = None; // 2e clic sur le bouton → ferme
                            self.popup_ext.clear();
                        } else {
                            self.open_ext_popup(&url, v["x"].as_f64().unwrap_or(10000.0));
                            self.popup_ext = eid;
                        }
                    }
                    "side" => {
                        let e = self.exts.iter().find(|e| e["id"] == eid.as_str()).cloned().unwrap_or(json!({"id": eid}));
                        self.open_side_panel(&url, json!({"id": e["id"], "name": e["name"], "icon": e["icon"], "page": page}));
                    }
                    _ => self.new_tab(Some(url), true, false),
                }
            }
            "popup-close" => {
                // la popup perd le focus juste après sa création : on l'ignore
                if v["lost"] == true && self.popup_at.elapsed() < Duration::from_millis(900) {
                    return;
                }
                self.popup = None;
                self.popup_ext.clear();
            }
            "popup-measure" => {
                if let Some(p) = &self.popup {
                    let (px, wid) = (self.proxy.clone(), self.wid);
                    let _ = p.evaluate_script_with_callback(
                        "(()=>{const d=document.documentElement,b=document.body||d;return [Math.max(b.scrollWidth,d.scrollWidth),Math.max(b.scrollHeight,d.scrollHeight)]})()",
                        move |r| {
                            let a: Vec<f64> = serde_json::from_str(&r).unwrap_or_default();
                            if a.len() == 2 {
                                let _ = px.send_event(Ev::PopupSize(wid, a[0], a[1]));
                            }
                        },
                    );
                }
            }
            "side-close" => self.close_side_panel(),
            "ovr" => {
                self.ovr_full = v["full"] == true;
                self.ovr_rects = rects_of(&v["rects"]);
                self.relayout();
            }
            // message (toast) affiché ou caché : ses zones, vides quand il disparaît
            "tip" => {
                let r = rects_of(&v["rects"]);
                if r != self.x.tip {
                    self.x.tip = r;
                    self.relayout();
                }
            }
            // chrome.sidePanel.open() appelé par une extension (ex. bouton « panneau latéral » de Phantom)
            "side-open" => {
                let uri = s("uri");
                let eid = uri.trim_start_matches("chrome-extension://").split('/').next().unwrap_or("").to_string();
                if let Some(e) = self.exts.iter().find(|e| e["id"] == eid.as_str()).cloned() {
                    let page = [s("page"), str_of(&e["side"]), str_of(&e["popup"])].into_iter().find(|p| !p.is_empty()).unwrap_or_default();
                    self.popup = None;
                    self.popup_ext.clear();
                    let url = format!("chrome-extension://{eid}/{}", page.trim_start_matches('/'));
                    self.open_side_panel(&url, json!({"id": e["id"], "name": e["name"], "icon": e["icon"], "page": page}));
                }
            }
            "side-tab" => {
                if let Some(p) = &self.sidep {
                    let url = p.url().unwrap_or_default();
                    self.close_side_panel();
                    self.new_tab(Some(url), true, false);
                }
            }
            // --- téléchargements ---
            "dl-list" => self.push_downloads(),
            "dl-cancel" => {
                if media::cancel(id) {
                    return;
                }
                let op = DLS.with(|m| m.borrow().get(&id).and_then(|l| l.last().cloned()));
                // (paused, it is already stopped for the engine, which then says nothing more)
                let ok = op.is_some_and(|op| unsafe { !dl_paused(&op) & op.Cancel().is_ok() });
                // plus d'opération à annuler (suivi perdu) : l'entrée passe en échec, la liste peut alors être vidée
                // (by the event of every end: the hidden page kept for it closes too)
                if !ok && self.downloads.iter().any(|d| d["id"].as_u64() == Some(id as u64) && d["state"] == "run") {
                    DLS.with(|m| m.borrow_mut().remove(&id));
                    let _ = self.proxy.send_event(Ev::Dl(json!({"id": id, "state": "fail", "paused": false})));
                }
            }
            "dl-pause" | "dl-go" => {
                if let Some(op) = DLS.with(|m| m.borrow().get(&id).and_then(|l| l.last().cloned())) {
                    let done = unsafe { if v["c"] == "dl-pause" { op.Pause() } else { dl_go(&op, id) } };
                    // (a silent download, dlwatch.rs, says nothing: its state is read here)
                    if done.is_ok() {
                        let _ = self.proxy.send_event(Ev::Dl(json!({"id": id, "state": "run", "paused": unsafe { dl_paused(&op) }})));
                    }
                }
            }
            "dl-open" | "dl-show" => {
                if let Some(d) = self.downloads.iter().find(|d| d["id"].as_u64() == Some(id as u64)) {
                    let path = str_of(&d["path"]);
                    unsafe {
                        if v["c"] == "dl-open" {
                            ShellExecuteW(None, w!("open"), &HSTRING::from(path), None, None, SW_SHOWNORMAL);
                        } else if let Some(fex) = defbrowser::folder_app() {
                            // Plume FEx ouvre les dossiers : il montre le fichier sélectionné dans son dossier
                            ShellExecuteW(None, w!("open"), &HSTRING::from(fex.as_os_str()), &HSTRING::from(format!("\"{path}\"")), None, SW_SHOWNORMAL);
                        } else {
                            ShellExecuteW(None, w!("open"), w!("explorer.exe"), &HSTRING::from(format!("/select,\"{path}\"")), None, SW_SHOWNORMAL);
                        }
                    }
                }
            }
            // une ligne de la liste (jamais un téléchargement en cours) ; un échec se relance dans un onglet, que
            // `dl_tab_cleanup` referme dès que le téléchargement démarre
            "dl-rm" => {
                self.downloads.retain(|d| d["id"].as_u64() != Some(id as u64) || d["state"] == "run");
                self.dl_let_go();
                self.push_downloads();
                self.push();
            }
            "dl-retry" => {
                let d = self.downloads.iter().find(|d| d["id"].as_u64() == Some(id as u64) && guard::dl_can_retry(d)).cloned();
                if let Some(d) = d {
                    // cut on the way: it goes on from where it stopped when the server allows it
                    let op = DLS.with(|m| m.borrow().get(&id).and_then(|l| l.last().cloned()));
                    if op.is_some_and(|op| unsafe { dl_go(&op, id) }.is_ok()) {
                        let _ = self.proxy.send_event(Ev::Dl(json!({"id": id, "state": "run", "paused": false})));
                        return;
                    }
                    self.downloads.retain(|x| x["id"] != d["id"]);
                    self.dl_let_go();
                    self.next_opener = self.tabs[self.active].id;
                    self.open_from(&str_of(&d["url"]), guard::Src::Page, How::Front);
                    self.next_opener = 0;
                    self.push_downloads();
                }
            }
            "dl-clear" => {
                // ce que cette fenêtre montre seulement (une fenêtre normale ne vide pas la liste d'une fenêtre InPrivate)
                let p = self.private_win;
                self.downloads.retain(|d| guard::dl_kept_on_clear(d, p));
                self.dl_let_go();
                self.push_downloads();
                self.push();
            }
            // --- navigateur par défaut ---
            "def-set" => {
                // version installée : (ré)inscrite dans Applications par défaut, puis la page des Paramètres Windows
                if setup::installed() {
                    defbrowser::register(&setup::exe());
                }
                defbrowser::open_settings();
                self.cfg["defLast"] = json!(now_ms());
                self.save();
                self.push();
            }
            "def-later" => {
                self.cfg["defLast"] = json!(now_ms());
                self.save();
                self.push();
            }
            "def-never" => {
                settings::mark(&mut self.cfg, "defAsk");
                self.set_cfg("defAsk", json!(false));
            }
            // --- réglages ---
            "set" => {
                let k = s("k");
                if !k.is_empty() && k != "onboarded" && k != "mod" && k != "cfgV" {
                    settings::mark(&mut self.cfg, &k);
                    self.set_cfg(&k, v["v"].clone());
                }
            }
            "onboard" => {
                self.cfg["name"] = json!(s("name").chars().take(40).collect::<String>());
                settings::apply_mode(&mut self.cfg, &s("mode"));
                self.cfg["onboarded"] = json!(true);
                self.cfg_effect_all();
                self.ubol_tick();
            }
            "mode" => {
                settings::apply_mode(&mut self.cfg, &s("mode"));
                self.cfg_effect_all();
            }
            // « Réinitialiser » une section, ou tout (sec vide)
            "reset" => {
                let sec = s("sec");
                settings::reset(&mut self.cfg, (!sec.is_empty()).then_some(sec.as_str()));
                self.cfg_effect_all();
            }
            "restart" => self.restart(),
            // --- DevTools intégrés ---
            "dt" => {
                if let Some(core) = self.dev_core()
                    && let Some(js) = self.dev.on_ui(&v, &core, &self.proxy)
                {
                    self.js(&js);
                }
            }
            "dt-close" => self.dev_close(),
            "dt-edge" => {
                if let Some(w) = self.active_view() {
                    w.open_devtools();
                }
            }
            other => {
                let c = other.to_string();
                self.on_ui07(&c, &v);
            }
        }
    }
}

/// Fenêtre Plume sans bordure (coins arrondis, mode sombre, icône).
fn make_window(
    target: &EventLoopWindowTarget<Ev>,
    pos: Option<tao::dpi::PhysicalPosition<i32>>,
    dark: bool,
    proxy: &EventLoopProxy<Ev>,
    wid: u32,
) -> Option<Window> {
    let mut b = WindowBuilder::new()
        .with_title("Plume")
        .with_window_icon(Icon::from_resource(1, None).ok())
        .with_taskbar_icon(Icon::from_resource(1, None).ok())
        .with_decorations(false)
        .with_undecorated_shadow(true)
        .with_drag_and_drop(false)
        .with_inner_size(tao::dpi::LogicalSize::new(1280.0, 820.0))
        .with_min_inner_size(tao::dpi::LogicalSize::new(480.0, 320.0));
    if let Some(p) = pos {
        b = b.with_position(p);
    }
    let window = b.build(target).ok()?;
    let hwnd = HWND(window.hwnd() as _);
    unsafe {
        let pref = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &pref as *const _ as _, 4);
        let dark: i32 = dark as i32;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
        let data = Box::into_raw(Box::new((proxy.clone(), wid))) as usize;
        let _ = SetWindowSubclass(hwnd, Some(parent_proc), 1, data);
    }
    // un lien ouvert depuis une autre application trouve cette fenêtre (même profil)
    defbrowser::mark_window(hwnd);
    Some(window)
}

/// Interface (onglets, barre d'adresse, panneaux) d'une fenêtre, servie par plume://.
fn build_ui(window: &Window, base: WebViewBuilder<'_>, proxy: &EventLoopProxy<Ev>, wid: u32) -> wry::Result<WebView> {
    let (p, pn) = (proxy.clone(), proxy.clone());
    let ui = base
        .with_custom_protocol("plume".into(), |_, req| {
            // images de la nouvelle page (#27) : plume://ui/ntp/image, plume://ui/ntp/daily
            if let Some((data, mime)) = req.uri().path().strip_prefix("/ntp/").and_then(look07::ntp_file) {
                return wry::http::Response::builder()
                    .header("Content-Type", mime)
                    .header("Cache-Control", "no-store")
                    .body(std::borrow::Cow::Owned(data))
                    .unwrap();
            }
            // Inter, la police de l'interface (SIL OFL, assets/fonts/OFL.txt)
            if req.uri().path() == "/inter.ttf" {
                let (code, data) = inter_font().map_or((404, Vec::new()), |d| (200, d));
                return wry::http::Response::builder().status(code).header("Content-Type", "font/ttf").body(std::borrow::Cow::Owned(data)).unwrap();
            }
            wry::http::Response::builder()
                .header("Content-Type", "text/html; charset=utf-8")
                .header("Cache-Control", "no-store")
                .body(std::borrow::Cow::Borrowed(ui_html().as_bytes()))
                .unwrap()
        })
        .with_url("plume://ui/")
        .with_bounds(Rect { position: PhysicalPosition::new(0, 0).into(), size: window.inner_size().into() })
        .with_background_color((28, 28, 30, 255))
        .with_devtools(cfg!(debug_assertions))
        .with_browser_accelerator_keys(false)
        .with_hotkeys_zoom(false)
        // le canal de l'interface : seul le document de l'interface (plume.ui, cadre principal : WebView2 ne livre
        // ici que les messages du document principal) parle à Plume ; tout autre expéditeur est ignoré
        .with_ipc_handler(move |r| {
            if guard::is_ui_origin(&r.uri().to_string()) {
                let _ = p.send_event(Ev::Ui(wid, r.body().clone()));
            }
        })
        // la vue de l'interface ne quitte jamais son origine : un lien lâché dessus (ou toute autre navigation) est
        // annulé, et une adresse http(s) s'ouvre dans un onglet
        .with_navigation_handler(move |uri| {
            if guard::is_ui_origin(&uri) {
                return true;
            }
            let _ = pn.send_event(Ev::Open(wid, uri, guard::Src::Page));
            false
        })
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .build_as_child(window)?;
    clip_siblings(&ui);
    engine::watch(&ui.webview(), proxy, Who::Win(wid));
    menus::hook_fields(&ui, wid, proxy);
    unsafe {
        let _ = hook_accel(&ui.controller(), proxy, Who::Win(wid));
        // SmartScreen vérifie les pages web, pas l'interface de Plume (servie par Plume lui-même)
        if let Ok(s9) = ui.webview().Settings().and_then(|s| s.cast::<ICoreWebView2Settings9>()) {
            let _ = s9.SetIsReputationCheckingRequired(false);
        }
    }
    Ok(ui)
}

/// Ajoute un script exécuté à la création de chaque document de la vue et rend son id WebView2 (attend la réponse en
/// pompant les messages, comme wry le fait pour ses propres scripts).
fn add_doc_script(core: &ICoreWebView2, js: &str) -> Option<String> {
    let (tx, rx) = std::sync::mpsc::channel();
    let done = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move |r, id| {
        let _ = tx.send(r.map(|_| id));
        Ok(())
    }));
    unsafe { core.AddScriptToExecuteOnDocumentCreated(&HSTRING::from(js), &done) }.ok()?;
    drop(done); // the engine holds it alone: let go without an answer, the wait ends at once
    wry::wait_for_answer(&rx, Duration::from_secs(10)).ok()?.ok()
}

/// Demande de fenêtre avec dimensions ou position = popup (et non un nouvel onglet).
fn is_popup(f: &wry::NewWindowFeatures) -> bool {
    f.size.is_some() || f.position.is_some()
}

/// Identifiant du cadre principal d'une page (relie les processus WebView2 aux onglets).
fn main_frame(v: &WebView) -> Option<u32> {
    unsafe {
        let c = v.webview().cast::<ICoreWebView2_20>().ok()?;
        let mut id = 0u32;
        c.FrameId(&mut id).ok()?;
        Some(id)
    }
}

/// Date locale « AAAA-MM-JJ » (statistiques par jour).
fn today() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
}

fn host_of(u: &str) -> &str {
    let rest = u.split_once("://").map_or(u, |(_, r)| r);
    rest.split(['/', '?', '#']).next().unwrap_or("")
}

fn str_of(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

fn strs(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect()
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Boîte de dialogue Windows « Ouvrir » ; `filter` comme « CSV (*.csv)\0*.csv\0*.*\0*.*\0\0 ».
pub(crate) fn open_file(owner: HWND, filter: &str) -> Option<PathBuf> {
    let mut buf = [0u16; 1024];
    let filter: Vec<u16> = filter.encode_utf16().collect();
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if unsafe { GetOpenFileNameW(&mut ofn) }.as_bool() {
        let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
        Some(PathBuf::from(String::from_utf16_lossy(&buf[..n])))
    } else {
        None
    }
}

/// Is `q`, in lower case, in the title or the address of this page of the history?
fn hist_has(h: &Value, q: &str) -> bool {
    let t = |k: &str| h[k].as_str().unwrap_or("");
    format!("{} {}", t("t"), t("u")).to_lowercase().contains(q)
}

/// Raccourcis clavier façon Chrome (interceptés avant la page).
fn accel(vk: u32, ctrl: bool, shift: bool, alt: bool) -> Option<Cmd> {
    if let Some(c) = tabs07::custom_accel(vk, ctrl, shift, alt) {
        return Some(c);
    }
    Some(match (ctrl, shift, alt, vk) {
        (true, false, true, 0x31..=0x39) => Cmd::Space((vk - 0x31) as usize), // Ctrl+Alt+1…9 : espaces
        (true, false, false, 0x54) => Cmd::NewTab,                            // Ctrl+T
        (true, false, false, 0x4E) => Cmd::NewWindow,                         // Ctrl+N
        (true, true, false, 0x4E) => Cmd::Private,                            // Ctrl+Maj+N
        (true, false, false, 0x57 | 0x73) => Cmd::Close,                      // Ctrl+W / Ctrl+F4
        (true, true, false, 0x54) => Cmd::Reopen,                             // Ctrl+Maj+T
        (true, false, false, 0x09 | 0x22) => Cmd::Next,                       // Ctrl+Tab / Ctrl+PgDn
        (true, true, false, 0x09) | (true, false, false, 0x21) => Cmd::Prev,
        (true, false, false, 0x31..=0x38) => Cmd::Nth((vk - 0x31) as usize),
        (true, false, false, 0x39) => Cmd::Last,
        (true, false, false, 0x4C | 0x4B | 0x45) | (false, false, false, 0x75) | (false, false, true, 0x44) => {
            Cmd::Focus // Ctrl+L / Ctrl+K / Ctrl+E / F6 / Alt+D
        }
        (true, false, false, 0x44) => Cmd::Star,        // Ctrl+D
        (true, true, false, 0x42) => Cmd::BmBar,        // Ctrl+Maj+B
        (true, false, false, 0x48) => Cmd::History,     // Ctrl+H
        (true, false, false, 0x4A) => Cmd::Downloads,   // Ctrl+J
        (false, false, false, 0x78) => Cmd::Reader,     // F9 (comme Edge)
        (false, false, false, 0x7A) => Cmd::Fullscreen, // F11
        (false, true, false, 0x1B) => Cmd::Tasks,       // Maj+Échap (gestionnaire de tâches)
        (true, true, false, 0x4A) if cfg!(debug_assertions) => Cmd::UiDev,
        (false, false, false, 0x7B) | (true, true, false, 0x49) => Cmd::Dev, // F12 / Ctrl+Maj+I
        _ => return None,
    })
}

unsafe fn hook_accel(ctrl: &ICoreWebView2Controller, p: &EventLoopProxy<Ev>, who: Who) -> Result<()> {
    let p = p.clone();
    let mut tok = 0i64;
    unsafe {
        ctrl.add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                let Some(a) = args else { return Ok(()) };
                let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
                a.KeyEventKind(&mut kind)?;
                if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN {
                    return Ok(());
                }
                let mut vk = 0u32;
                a.VirtualKey(&mut vk)?;
                let down = |k: VIRTUAL_KEY| GetKeyState(k.0 as i32) < 0;
                if let Some(c) = accel(vk, down(VK_CONTROL), down(VK_SHIFT), down(VK_MENU)) {
                    a.SetHandled(true)?;
                    let _ = p.send_event(Ev::Cmd(who, c));
                } else if matches!(vk, 0x30 | 0x60) && down(VK_CONTROL) && !down(VK_SHIFT) && !down(VK_MENU) {
                    // Ctrl+0: the page may use it too, so it still gets it; the zoom kept for its site is forgotten
                    let _ = p.send_event(Ev::Cmd(who, Cmd::Zoom0));
                }
                Ok(())
            })),
            &mut tok,
        )
    }
}

/// Bloqueur de pubs, téléchargements, suivi URL / favicon / historique, raccourcis : via l'API WebView2.
unsafe fn hook_tab(v: &WebView, id: u32, wid: u32, private: bool, proxy: &EventLoopProxy<Ev>) -> Result<()> {
    unsafe {
        let core = v.webview();
        engine::watch(&core, proxy, Who::Tab(id));
        hook_accel(&v.controller(), proxy, Who::Tab(id))?;
        let _ = site07::hook_site(&core, id, proxy);
        let _ = frames::hook(&core, id, proxy);
        let pf = proxy.clone();
        let mut tok0 = 0i64;
        v.controller().add_GotFocus(
            &FocusChangedEventHandler::create(Box::new(move |_, _| {
                let _ = pf.send_event(Ev::Cmd(Who::Tab(id), Cmd::PageFocus));
                Ok(())
            })),
            &mut tok0,
        )?;
        // Toutes les sous-requêtes passent par le filtre (HashSet : coût négligeable)
        match core.cast::<ICoreWebView2_22>() {
            Ok(c) => c.AddWebResourceRequestedFilterWithRequestSourceKinds(
                w!("*"),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            )?,
            Err(_) => core.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?,
        }
        let env = v.environment();
        let mut tok = 0i64;
        let p = proxy.clone();
        core.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |s, args| {
                let (Some(s), Some(a)) = (s, args) else { return Ok(()) };
                let mut ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
                a.ResourceContext(&mut ctx)?;
                if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT {
                    return Ok(()); // on ne bloque jamais la page elle-même
                }
                if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE || ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT {
                    let mut src = PWSTR::null();
                    s.Source(&mut src)?;
                    let f = adblock::lite(&import::host_of(&webview2_com::take_pwstr(src)));
                    let bit = if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE { adblock::LITE_IMG } else { adblock::LITE_FONT };
                    if f & bit != 0 {
                        a.SetResponse(&env.CreateWebResourceResponse(None, 403, w!("Lite"), w!(""))?)?;
                        return Ok(());
                    }
                }
                let mut u = PWSTR::null();
                a.Request()?.Uri(&mut u)?;
                let u = webview2_com::take_pwstr(u);
                let bh = host_of(&u).split(':').next().unwrap_or("").to_string();
                if !adblock::listed(&bh) {
                    return Ok(());
                }
                let mut src = PWSTR::null();
                s.Source(&mut src)?;
                if adblock::allowed(&import::host_of(&webview2_com::take_pwstr(src))) {
                    return Ok(());
                }
                let r = env.CreateWebResourceResponse(None, 403, w!("Blocked"), w!(""))?;
                a.SetResponse(&r)?;
                let _ = p.send_event(Ev::Blocked(id, bh));
                Ok(())
            })),
            &mut tok,
        )?;
        // une vidéo passe en plein écran → la fenêtre aussi (#30)
        let pf = proxy.clone();
        core.add_ContainsFullScreenElementChanged(
            &ContainsFullScreenElementChangedEventHandler::create(Box::new(move |s, _| {
                if let Some(s) = s {
                    let mut on = BOOL(0);
                    s.ContainsFullScreenElement(&mut on)?;
                    let _ = pf.send_event(Ev::PageFs(id, on.as_bool()));
                }
                Ok(())
            })),
            &mut tok,
        )?;
        let pfb = proxy.clone();
        core.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |s, args| {
                if let (Some(s), Some(args)) = (s, args) {
                    let mut u = PWSTR::null();
                    args.Uri(&mut u)?;
                    let uri = webview2_com::take_pwstr(u);
                    let host = import::host_of(&uri);
                    // session de focus : site bloqué → page de blocage douce (#34)
                    if uri.starts_with("http") && tools07::focus_blocked(&host) {
                        args.SetCancel(true)?;
                        let _ = pfb.send_event(Ev::FocusBlock(id, uri));
                        return Ok(());
                    }
                    // garde anti-détournement : juste après avoir ouvert une fenêtre, la page ne part pas vers un
                    // autre site par script (pub « popunder » qui renvoie l'onglet d'origine vers la pub)
                    if let Some(popup) = popups::recent(id) {
                        let (mut user, mut redir) = (BOOL(0), BOOL(0));
                        args.IsUserInitiated(&mut user)?;
                        args.IsRedirected(&mut redir)?;
                        let mut kind = COREWEBVIEW2_NAVIGATION_KIND_NEW_DOCUMENT;
                        if let Ok(a3) = args.cast::<ICoreWebView2NavigationStartingEventArgs3>() {
                            let _ = a3.NavigationKind(&mut kind);
                        }
                        let mut from = PWSTR::null();
                        s.Source(&mut from)?;
                        let from = webview2_com::take_pwstr(from);
                        if !redir.as_bool() && kind == COREWEBVIEW2_NAVIGATION_KIND_NEW_DOCUMENT {
                            match popups::steer(&popup, &from, &uri, user.as_bool()) {
                                popups::Steer::Go => {}
                                popups::Steer::Drop => {
                                    args.SetCancel(true)?;
                                    let _ = pfb.send_event(Ev::Blocked(id, popups::host(&uri)));
                                    return Ok(());
                                }
                            }
                        }
                    }
                    let js_off = adblock::lite(&host) & adblock::LITE_JS != 0;
                    let st = s.Settings()?;
                    let mut on = BOOL(1);
                    st.IsScriptEnabled(&mut on)?;
                    if on.as_bool() == js_off {
                        st.SetIsScriptEnabled(!js_off)?;
                    }
                    let mut n = 0u64;
                    args.NavigationId(&mut n)?;
                    let _ = pfb.send_event(Ev::Way(id, n, true));
                }
                Ok(())
            })),
            &mut tok,
        )?;
        let p = proxy.clone();
        core.add_SourceChanged(
            &SourceChangedEventHandler::create(Box::new(move |s, args| {
                if let Some(s) = s {
                    let (mut u, mut new) = (PWSTR::null(), BOOL(1));
                    s.Source(&mut u)?;
                    if let Some(a) = args {
                        a.IsNewDocument(&mut new)?;
                    }
                    let _ = p.send_event(Ev::Url(id, webview2_com::take_pwstr(u), !new.as_bool()));
                }
                Ok(())
            })),
            &mut tok,
        )?;
        // https://localhost… sur un serveur de dev en HTTP → on réessaie en http:// (comme Chrome)
        let pc = proxy.clone();
        core.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |s, args| {
                if let (Some(s), Some(args)) = (s, args) {
                    // navigation finie, arrêtée ou refusée (204, stop()) : la barre reprend le document affiché
                    let mut cur = PWSTR::null();
                    if s.Source(&mut cur).is_ok() {
                        let _ = pc.send_event(Ev::Url(id, webview2_com::take_pwstr(cur), false));
                    }
                    let mut n = 0u64;
                    args.NavigationId(&mut n)?;
                    let _ = pc.send_event(Ev::Way(id, n, false));
                    let mut ok = BOOL(0);
                    let mut st = COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN;
                    args.IsSuccess(&mut ok)?;
                    args.WebErrorStatus(&mut st)?;
                    if !ok.as_bool() && st != COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED {
                        let mut u = PWSTR::null();
                        s.Source(&mut u)?;
                        let u = webview2_com::take_pwstr(u);
                        if let Some(rest) = u.strip_prefix("https://").filter(|r| address::is_local(r)) {
                            s.Navigate(&HSTRING::from(format!("http://{rest}")))?;
                        }
                    }
                }
                Ok(())
            })),
            &mut tok,
        )?;
        let p = proxy.clone();
        core.add_HistoryChanged(
            &HistoryChangedEventHandler::create(Box::new(move |s, _| {
                if let Some(s) = s {
                    let (mut b, mut f) = (BOOL(0), BOOL(0));
                    s.CanGoBack(&mut b)?;
                    s.CanGoForward(&mut f)?;
                    let _ = p.send_event(Ev::Nav(id, b.as_bool(), f.as_bool()));
                }
                Ok(())
            })),
            &mut tok,
        )?;
        if let Ok(c15) = core.cast::<ICoreWebView2_15>() {
            let p = proxy.clone();
            c15.add_FaviconChanged(
                &FaviconChangedEventHandler::create(Box::new(move |s, _| {
                    if let Some(s) = s.and_then(|s| s.cast::<ICoreWebView2_15>().ok()) {
                        let mut u = PWSTR::null();
                        s.FaviconUri(&mut u)?;
                        let _ = p.send_event(Ev::Fav(id, webview2_com::take_pwstr(u)));
                    }
                    Ok(())
                })),
                &mut tok,
            )?;
        }
        // Téléchargements : notre propre panneau au lieu de la bulle d'Edge, « Enregistrer sous » si demandé
        if let Ok(c4) = core.cast::<ICoreWebView2_4>() {
            let p = proxy.clone();
            c4.add_DownloadStarting(
                &DownloadStartingEventHandler::create(Box::new(move |_, args| {
                    let Some(a) = args else { return Ok(()) };
                    a.SetHandled(true)?;
                    let op = a.DownloadOperation()?;
                    // reprise après une coupure : la même ligne et le même fichier, sans redemander où l'enregistrer
                    if let Some((did, path)) = dl_resumed(&op) {
                        a.SetResultFilePath(&HSTRING::from(path))?;
                        return track_dl(&op, did, &p, json!({"id": did, "state": "run", "recv": 0}));
                    }
                    let mut path = PWSTR::null();
                    a.ResultFilePath(&mut path)?;
                    let mut path = webview2_com::take_pwstr(path);
                    // bac à sable de test (setup::sandbox_downloads) : jamais le vrai dossier Téléchargements
                    if let Some(dir) = setup::sandbox_downloads() {
                        let f = setup::free_file(&dir, &path);
                        a.SetResultFilePath(&HSTRING::from(f.as_path()))?;
                        path = f.to_string_lossy().into_owned();
                    }
                    let mut uri = PWSTR::null();
                    op.Uri(&mut uri)?;
                    let mut total = 0i64;
                    op.TotalBytesToReceive(&mut total)?;
                    let did = DL_ID.fetch_add(1, Ordering::Relaxed) + 1;
                    // "tab" : l'onglet d'origine garde sa page ouverte tant que le téléchargement dure ; "wid" : sa
                    // fenêtre, quand la vue n'est pas un onglet ; "priv" : listé seulement dans les fenêtres InPrivate
                    let start = json!({"id": did, "name": dl_name(&path), "path": path, "url": webview2_com::take_pwstr(uri),
                        "total": total, "recv": 0, "state": "run", "t": now_ms(), "tab": id, "wid": wid, "priv": private});
                    if DL_ASK.load(Ordering::Relaxed) {
                        // la boîte « Enregistrer sous » s'ouvre depuis la boucle ; le téléchargement attend grâce au report
                        let wait = a.GetDeferral()?;
                        DL_WAIT.with(|m| m.borrow_mut().insert(did, (a, wait, op, start)));
                        let _ = p.send_event(Ev::DlAsk(did));
                        return Ok(());
                    }
                    track_dl(&op, did, &p, start)
                })),
                &mut tok,
            )?;
        }
        Ok(())
    }
}

fn dl_name(path: &str) -> String {
    std::path::Path::new(path).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Coupé par le réseau, pas encore repris ni abandonné : l'opération reste « en cours », avec une raison d'arrêt.
unsafe fn dl_cut(op: &ICoreWebView2DownloadOperation) -> bool {
    let (mut st, mut why) = (COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED, COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NONE);
    let read = unsafe { op.State(&mut st).is_ok() && op.InterruptReason(&mut why).is_ok() };
    read && st == COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS && why != COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NONE
}

/// Paused by the person: the engine calls it interrupted, with that reason.
unsafe fn dl_paused(op: &ICoreWebView2DownloadOperation) -> bool {
    let (mut st, mut why) = (COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED, COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NONE);
    let read = unsafe { op.State(&mut st).is_ok() && op.InterruptReason(&mut why).is_ok() };
    read && st == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED && why == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_PAUSED
}

/// Goes on with a paused or cut download; an error when the engine cannot.
unsafe fn dl_go(op: &ICoreWebView2DownloadOperation, did: u32) -> Result<()> {
    let mut can = BOOL::default();
    unsafe { op.CanResume(&mut can)? };
    if !can.as_bool() {
        return Err(E_FAIL.into());
    }
    DL_GO.with(|g| g.borrow_mut().push(did));
    unsafe { op.Resume() }
}

/// Quand la connexion est coupée, le moteur redemande le fichier tout seul (cinq fois au plus) et l'annonce comme un
/// nouveau téléchargement ; l'opération d'avant ne dit plus rien. → le téléchargement que `op` continue, et son fichier.
unsafe fn dl_resumed(op: &ICoreWebView2DownloadOperation) -> Option<(u32, String)> {
    let text = |o: &ICoreWebView2DownloadOperation, file: bool| unsafe {
        let mut p = PWSTR::null();
        if file { o.ResultFilePath(&mut p) } else { o.Uri(&mut p) }.ok()?;
        Some(webview2_com::take_pwstr(p)).filter(|s| !s.is_empty())
    };
    let url = text(op, false)?;
    DLS.with(|m| {
        let m = m.borrow();
        let mut last = m.iter().filter_map(|(k, l)| Some((*k, l.last()?)));
        let told = |k: &u32| DL_GO.with(|g| g.borrow().contains(k));
        last.find(|(k, o)| (unsafe { dl_cut(o) } || told(k)) && text(o, false).as_ref() == Some(&url)).and_then(|(k, o)| Some((k, text(o, true)?)))
    })
}

/// Téléchargement accepté : il entre dans la liste, sa progression et sa fin arrivent à la boucle,
/// et l'opération est gardée pour pouvoir l'annuler.
unsafe fn track_dl(op: &ICoreWebView2DownloadOperation, did: u32, p: &EventLoopProxy<Ev>, start: Value) -> Result<()> {
    let _ = p.send_event(Ev::Dl(start));
    let mut tok = 0i64;
    let (p2, last) = (p.clone(), Cell::new(Instant::now()));
    unsafe {
        op.add_BytesReceivedChanged(
            &BytesReceivedChangedEventHandler::create(Box::new(move |s, _| {
                if let Some(s) = s.filter(|_| last.get().elapsed() > Duration::from_millis(300)) {
                    last.set(Instant::now());
                    let (mut r, mut t) = (0i64, 0i64);
                    s.BytesReceived(&mut r)?;
                    s.TotalBytesToReceive(&mut t)?;
                    // (it moves again: a later download of the same address is another one)
                    DL_GO.with(|g| g.borrow_mut().retain(|k| *k != did));
                    let _ = p2.send_event(Ev::Dl(json!({"id": did, "recv": r, "total": t})));
                }
                Ok(())
            })),
            &mut tok,
        )?;
        let p3 = p.clone();
        op.add_StateChanged(
            &StateChangedEventHandler::create(Box::new(move |s, _| {
                if let Some(s) = s {
                    let mut st = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
                    s.State(&mut st)?;
                    let (mut r, mut t) = (0i64, 0i64);
                    s.BytesReceived(&mut r)?;
                    s.TotalBytesToReceive(&mut t)?;
                    let paused = dl_paused(&s);
                    let state = match st {
                        COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED => "done",
                        COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED if !paused => "fail",
                        _ => "run",
                    };
                    let mut m = json!({"id": did, "state": state, "recv": r, "total": t, "paused": paused});
                    if state == "done" {
                        // chemin final (Windows a pu ajouter « (1) » au nom)
                        let mut fp = PWSTR::null();
                        if s.ResultFilePath(&mut fp).is_ok() {
                            let f = webview2_com::take_pwstr(fp);
                            if !f.is_empty() {
                                m["name"] = json!(dl_name(&f));
                                m["path"] = json!(f);
                            }
                        }
                    }
                    let _ = p3.send_event(Ev::Dl(m));
                    // cut, but the engine can go on from there: kept for « Try again » (let go by `dl_let_go`)
                    let mut more = BOOL::default();
                    let keep = state == "fail" && s.CanResume(&mut more).is_ok() && more.as_bool();
                    if state != "run" && !keep {
                        DLS.with(|m| m.borrow_mut().remove(&did));
                    }
                }
                Ok(())
            })),
            &mut tok,
        )?;
    }
    DLS.with(|m| m.borrow_mut().entry(did).or_default().push(op.clone()));
    Ok(())
}

unsafe extern "system" fn parent_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, data: usize) -> LRESULT {
    unsafe {
        let (proxy, wid) = &*(data as *const (EventLoopProxy<Ev>, u32));
        match msg {
            WM_ERASEBKGND => {
                let mut rc = RECT::default();
                let _ = GetClientRect(h, &mut rc);
                let br = CreateSolidBrush(COLORREF(0x001E1C1C)); // #1c1c1e
                FillRect(HDC(wp.0 as _), &rc, br);
                let _ = DeleteObject(br.into());
                return LRESULT(1);
            }
            WM_POWERBROADCAST => {
                let _ = proxy.send_event(Ev::Power);
            }
            // Windows closes the session (shutdown, sign-out, restart after an update): the loop saves everything now,
            // then the last write is waited for. Refused by another program (`wp` 0), Plume Web simply goes on.
            WM_QUERYENDSESSION => {
                let _ = proxy.send_event(Ev::Ending);
                engine::nap(Duration::from_millis(300));
            }
            WM_ENDSESSION if wp.0 != 0 => {
                if store::flush(Duration::from_secs(4)) {
                    recover::closed();
                }
            }
            WM_ENDSESSION => {
                let _ = proxy.send_event(Ev::Do(Box::new(|app: &mut App| app.session_goes_on())));
            }
            WM_ACTIVATE => {
                let _ = proxy.send_event(Ev::Active(*wid, (wp.0 & 0xffff) as u32 != WA_INACTIVE));
            }
            // lien envoyé par un autre lancement de Plume (navigateur par défaut)
            WM_COPYDATA => {
                if let Some(u) = defbrowser::received(lp) {
                    let _ = proxy.send_event(Ev::Remote(*wid, u));
                    return LRESULT(1);
                }
            }
            WM_NCDESTROY => defbrowser::unmark_window(h),
            // déplacement à la souris : un onglet seul lâché sur la barre d'une autre fenêtre la rejoint
            WM_MOVING => {
                let _ = proxy.send_event(Ev::Moving(*wid, false));
            }
            WM_EXITSIZEMOVE => {
                let _ = proxy.send_event(Ev::Moving(*wid, true));
            }
            _ => {}
        }
        DefSubclassProc(h, msg, wp, lp)
    }
}

/// Onglet d'une page de Plume (plume://settings, plume://downloads…, option « pageTabs ») : pas de page web,
/// l'interface affiche le panneau de la page à sa place.
pub(crate) fn internal(url: &str) -> bool {
    url.starts_with("plume://")
}

/// Fenêtre de premier niveau visible sous `p`, dans l'ordre d'affichage, sans compter `skip` (la fenêtre qu'on
/// déplace) ni les fenêtres transparentes aux clics ou masquées (superpositions de jeux, fenêtres « fantômes »).
fn top_window_at(p: POINT, skip: isize) -> Option<isize> {
    unsafe {
        let mut h = GetTopWindow(None).ok()?;
        loop {
            let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut u32 as _, 4);
            let mut r = RECT::default();
            if h.0 as isize != skip
                && IsWindowVisible(h).as_bool()
                && !IsIconic(h).as_bool()
                && cloaked == 0
                && ex & WS_EX_TRANSPARENT.0 == 0
                && GetWindowRect(h, &mut r).is_ok()
                && PtInRect(&r, p).as_bool()
            {
                return Some(h.0 as isize);
            }
            h = GetWindow(h, GW_HWNDNEXT).ok()?;
        }
    }
}

/// Zones `[x, y, largeur, hauteur]` envoyées par l'interface.
fn rects_of(v: &Value) -> Vec<[f64; 4]> {
    v.as_array().into_iter().flatten().filter_map(|r| Some([r[0].as_f64()?, r[1].as_f64()?, r[2].as_f64()?, r[3].as_f64()?])).collect()
}

/// Texte tapé → URL (ou recherche)
fn to_url(s: &str, search: &str) -> String {
    let s = s.trim();
    if s.is_empty() { String::new() } else { address::typed(s).unwrap_or_else(|| search::fill(search, s)) }
}

/// Hauteur (px logiques) de la ligne d'adresse des fenêtres popup.
const POPUP_STRIP: f64 = 30.0;

/// Ligne d'adresse d'une fenêtre popup : un champ Windows en lecture seule (la page ne peut ni le couvrir ni
/// l'imiter, il est hors de sa vue). Renvoie son HWND.
fn popup_strip(win: &Window) -> isize {
    static FONT: OnceLock<isize> = OnceLock::new();
    unsafe {
        let style = WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | (ES_READONLY as u32) | (ES_AUTOHSCROLL as u32));
        let h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("EDIT"), w!(""), style, 0, 0, 10, 10, Some(HWND(win.hwnd() as _)), None, None, None)
            .map(|h| h.0 as isize)
            .unwrap_or(0);
        if h != 0 {
            let k = win.scale_factor();
            let font = *FONT.get_or_init(|| {
                CreateFontW(
                    -((14.0 * k) as i32),
                    0,
                    0,
                    0,
                    400,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET,
                    OUT_DEFAULT_PRECIS,
                    CLIP_DEFAULT_PRECIS,
                    CLEARTYPE_QUALITY,
                    0,
                    w!("Segoe UI"),
                )
                .0 as isize
            });
            SendMessageW(HWND(h as _), WM_SETFONT, Some(WPARAM(font as usize)), Some(LPARAM(1)));
        }
        h
    }
}

/// Ce que montre la ligne d'adresse : l'origine du document (https), « Non sécurisé » devant une page http,
/// sinon l'adresse elle-même (about:blank, data:…), jamais le titre que la page choisit.
fn popup_label(url: &str, not_secure: &str) -> String {
    match site07::origin(url) {
        Some(o) if o.starts_with("https://") => o,
        Some(o) => format!("{not_secure} — {o}"),
        None => url.chars().take(200).collect(),
    }
}

fn popup_address(edit: isize, url: &str) {
    if edit != 0 {
        let text = popup_label(url, i18n::tr("Not secure"));
        unsafe {
            let _ = SetWindowTextW(HWND(edit as _), &HSTRING::from(text));
        }
    }
}

/// La ligne d'adresse en haut de la fenêtre popup, la page dessous.
fn popup_layout(win: &Window, v: &WebView, edit: isize) {
    let s = win.inner_size();
    let k = win.scale_factor();
    let strip = (POPUP_STRIP * k).round() as u32;
    unsafe {
        let m = (8.0 * k) as i32;
        let eh = (20.0 * k) as i32;
        let _ = MoveWindow(HWND(edit as _), m, (strip as i32 - eh) / 2, s.width as i32 - 2 * m, eh, true);
    }
    let _ =
        v.set_bounds(Rect { position: PhysicalPosition::new(0, strip as i32).into(), size: PhysicalSize::new(s.width, s.height.saturating_sub(strip)).into() });
}

/// Les vues de wry ne se découpent pas entre elles (pas de WS_CLIPSIBLINGS) : sans ça, la page
/// se dessine par-dessus l'interface même quand celle-ci est devant. On l'ajoute à chaque vue.
fn clip_siblings(v: &WebView) {
    unsafe {
        let mut host = HWND::default();
        if v.controller().ParentWindow(&mut host).is_ok() && !host.is_invalid() {
            let st = GetWindowLongPtrW(host, GWL_STYLE);
            SetWindowLongPtrW(host, GWL_STYLE, st | WS_CLIPSIBLINGS.0 as isize);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(url: &str) -> Tab {
        Tab::new(1, url.into(), "T".into(), String::new())
    }

    #[test]
    fn the_history_is_searched_in_titles_and_addresses() {
        let h = json!({"u": "https://Shop.example/Cat", "t": "Les Étoiles"});
        for (q, found) in [("étoiles", true), ("shop.example/cat", true), ("dog", false), ("", true)] {
            assert_eq!(hist_has(&h, q), found, "{q}");
        }
        assert!(hist_has(&json!({"u": "https://a.example/"}), "a.ex"), "a page without a title");
    }

    #[test]
    fn a_window_kept_for_the_next_start() {
        let mut private = tab("https://secret.example/");
        private.private = true;
        let mut two = tab("https://two.example/");
        (two.pinned, two.cont, two.group) = (true, 2, 4);
        let x = WinX { space: 3, stash: vec![(0, vec![tab("https://main.example/"), tab("")], 0)], ..Default::default() };
        let w = kept_window(&[tab(""), tab("https://one.example/"), private, two], 3, &x).unwrap();
        let got: Vec<(String, u64)> = w["session"].as_array().unwrap().iter().map(|t| (str_of(&t["u"]), t["sp"].as_u64().unwrap())).collect();
        assert_eq!(got, [("https://one.example/".into(), 3), ("https://two.example/".into(), 3), ("https://main.example/".into(), 0)]);
        assert_eq!((&w["active"], &w["space"]), (&json!(1), &json!(3)), "the one in front, among those kept");
        let t = &w["session"][1];
        assert_eq!((&t["pin"], &t["c"], &t["g"]), (&json!(true), &json!(2), &json!(4)));
        // empty and InPrivate tabs only: nothing
        let mut private = tab("https://secret.example/");
        private.private = true;
        assert!(kept_window(&[tab(""), private], 0, &WinX::default()).is_none());
    }

    #[test]
    fn another_document_starts_from_nothing() {
        let mut t = tab("https://a.example/form");
        (t.dirty, t.call, t.speaking, t.blocked) = (true, true, true, 3);
        t.info = Some(json!({"k": "save"}));
        t.new_document();
        assert!(!t.dirty && !t.call && !t.speaking && t.blocked == 0 && t.nav == 1);
        assert!(t.info.is_some(), "the question about a password stays");
        assert_eq!(t.to_reopen().unwrap()["c"], 0);
    }

    #[test]
    fn a_page_one_listens_to_is_kept() {
        let mut t = tab("https://a.example/");
        assert!(!t.heard(true));
        t.audio = 2;
        assert!(!t.heard(true), "it has played, it does not any more");
        t.audio = 1;
        assert!(t.heard(true) && !t.heard(false));
        t.still();
        t.speaking = true;
        assert!(t.heard(false), "read aloud");
        t.still();
        t.pip = true;
        assert!(t.heard(false) && !t.private);
    }

    #[test]
    fn a_tab_never_shown_keeps_its_last_visit() {
        let (mut asleep, mut page) = (tab("https://a.example/"), tab("plume://settings"));
        (asleep.lv, page.lv) = (5, 5);
        asleep.left();
        page.left();
        assert_eq!(asleep.lv, 5);
        assert!(page.lv > 5, "a page of Plume was on screen, without a view");
    }

    #[test]
    fn visits_are_counted_by_address() {
        let mut h = vec![json!({"u": "/old", "c": 4}), json!({"u": "/a", "c": 1})];
        let v = |u: &str| json!({"u": u, "t": "T"});
        visit(&mut h, None, v("/a"));
        visit(&mut h, None, v("/b"));
        let seen = |h: &[Value]| h.iter().map(|x| (str_of(&x["u"]), x["c"].as_u64().unwrap())).collect::<Vec<_>>();
        let list = |l: &[(&str, u64)]| l.iter().map(|x| (x.0.to_string(), x.1)).collect::<Vec<_>>();
        assert_eq!(seen(&h), list(&[("/b", 1), ("/a", 2), ("/old", 4)]));
        // a page that keeps changing its address: the last one takes the place of the one before
        visit(&mut h, Some("/b"), v("/c"));
        visit(&mut h, Some("/c"), v("/old"));
        assert_eq!(seen(&h), list(&[("/old", 5), ("/a", 2)]));
        // an address known from before only loses this visit
        visit(&mut h, Some("/old"), v("/d"));
        assert_eq!(seen(&h), list(&[("/d", 1), ("/old", 4), ("/a", 2)]));
    }
}
