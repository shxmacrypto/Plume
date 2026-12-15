//! La fenêtre de Plume Suite : une carte par application (installer, ouvrir, retirer), sur deux colonnes quand la
//! place le permet et qui défilent sous la barre de titre, et les mises à jour de toute la suite (l'écran des nouveautés,
//! qui prend la place de la liste, est dans screen.rs). Les opérations longues (installeur, téléchargement) tournent sur
//! un autre fil ; la fenêtre reste vivante.

use crate::{
    apps::{self, ALL, App, COUNT},
    i18n::{Strings, fill},
    news::News,
    pages::{self, Page, tr},
    screen::Screen,
    startup,
};
use plume_ui::{Align, Area, Button, Canvas, Color, Cursor, Cx, Event, Font, Gfx, Handler, Hits, PaintCx, Pt, Rect, Theme, Window, m, rect};
use std::{
    any::Any,
    rc::Rc,
    time::{Duration, Instant},
};
use windows::{
    Win32::Graphics::Imaging::{
        GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapPaletteTypeMedianCut,
        WICDecodeMetadataCacheOnLoad,
    },
    core::Interface,
};

pub const SITE: &str = "https://plumeweb.netlify.app/";
const TOAST_TIMER: usize = 1;
/// Les logos des applications, dans l'ordre de [`ALL`], puis celui de Plume Suite.
const LOGOS: [&[u8]; COUNT + 1] = [
    include_bytes!("../../../assets/brand/plume-web-256.png"),
    include_bytes!("../../../assets/brand/plume-fex-256.png"),
    include_bytes!("../../../assets/brand/plume-mail-256.png"),
    include_bytes!("../../../assets/brand/plume-viewer-256.png"),
    include_bytes!("../../../assets/brand/plume-music-256.png"),
    include_bytes!("../../../assets/brand/plume-drop-256.png"),
    include_bytes!("../../../assets/brand/plume-launcher-256.png"),
    include_bytes!("../../../assets/brand/plume-passwords-256.png"),
    include_bytes!("../../../assets/brand/plume-media-256.png"),
    include_bytes!("../../../assets/brand/plume-task-256.png"),
    include_bytes!("../../../assets/brand/plume-clean-256.png"),
    include_bytes!("../../../assets/brand/plume-backup-256.png"),
    include_bytes!("../../../assets/brand/plume-clipboard-256.png"),
    include_bytes!("../../../assets/brand/plume-pdf-256.png"),
    include_bytes!("../../../assets/brand/plume-calendar-256.png"),
    include_bytes!("../../../assets/brand/plume-convert-256.png"),
    include_bytes!("../../../assets/brand/plume-notepad-256.png"),
    include_bytes!("../../../assets/brand/plume-cut-256.png"),
    include_bytes!("../../../assets/brand/plume-create-256.png"),
    include_bytes!("../../../assets/brand/plume-boost-256.png"),
    include_bytes!("../../../assets/brand/plume-suite-256.png"),
];
/// Le logo de Plume Suite (dans la barre de titre).
pub const SUITE_LOGO: usize = COUNT;
/// Hauteur d'une carte d'application, et l'espace entre deux cartes.
const CARD_H: f32 = 132.0;
const GAP: f32 = 14.0;
/// Hauteur du pied de fenêtre (version, liens).
const FOOT_H: f32 = 44.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Id {
    /// The tabs in the title bar (Apps, Today, Settings), the pages of Settings, and a place of the page that shows
    /// (the page's own number for it).
    Tab(usize),
    Sub(usize),
    Page(u16),
    /// The language: its link in the footer, a line of its list (0: Windows' language, then `plume_ui::lang::ALL`),
    /// and the rest of the window while the list is open.
    Language,
    Lang(usize),
    LangDim,
    Min,
    Max,
    Close,
    Install(usize),
    Open(usize),
    Remove(usize),
    /// "Set as default": the app registers its file types, then Windows' Default apps page opens.
    SetDefault(usize),
    /// The three dots of an installed app's card, a line of its menu, and the rest of the window while it is open
    /// (card_menu.rs).
    More(usize),
    MenuLine(usize),
    MenuDim,
    Update,
    Check,
    Site,
    Notes,
    /// The "show what's new when Windows starts" switch.
    Startup,
    /// The what's new screen: open it, its pictures (previous, next, a dot, the picture itself), its answers, its links.
    WhatsNew,
    Prev,
    Next,
    Dot(usize),
    Slide,
    Later,
    Skip,
    GotIt,
    Back,
    FullNotes,
    /// Below the pictures: the "What you missed" heading (brings it to the top) and its "All release notes" link.
    Missed,
    MissedMore,
    /// The video, first slide of the screen (video_slide.rs): its play / pause button (also on the poster, at its end,
    /// after a failed download), its seek bar, sound button, volume, large view, and the picture of the large view.
    VideoPlay,
    VideoSeek,
    VideoMute,
    VideoVolume,
    VideoLarge,
    VideoStage,
    /// The removal dialog: confirm, cancel, and the dimmed window behind it (clicks there do nothing).
    DialogOk,
    DialogCancel,
    DialogDim,
    /// The first-launch screen's "Get started" (welcome.rs; its other places are `Page(n)` while it shows).
    GetStarted,
    /// The buttons of "Report a problem" (report.rs): Send, the two kinds, Copy, Save, Open Discord, Close.
    ReportSend,
    ReportProblem,
    ReportIdea,
    ReportCopy,
    ReportSave,
    ReportDiscord,
    ReportClose,
    /// "Restart them": the apps still running the version before (stale.rs).
    Stale,
}

/// Où en sont les mises à jour de la suite.
#[derive(Clone, Debug, PartialEq)]
pub enum Upd {
    /// Build de développement (hors du dossier d'installation) : rien n'est vérifié.
    Dev,
    Checking,
    UpToDate,
    Offline,
    Available(String),
    Downloading(String, u32),
    Installing,
    Done,
    Failed(String),
}

/// What the window shows under its title bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Apps,
    Today,
    Settings,
}

/// A question a page asks in a dialog: its title and text (separated by an empty line), its OK button, and the
/// place of the page that OK clicks.
pub struct Ask {
    pub text: String,
    pub ok: String,
    pub danger: bool,
    pub n: u16,
}

pub struct Hub {
    pub win: Window,
    gfx: Rc<Gfx>,
    pub theme: Theme,
    pub s: &'static Strings,
    pub hits: Hits<Id>,
    pub hover: Option<Id>,
    pressed: Option<Id>,
    pub installed: [bool; COUNT],
    /// Application en cours d'installation (vrai) ou de retrait (faux).
    pub busy: Option<(usize, bool)>,
    pub upd: Upd,
    /// Mettre à jour dès que la vérification aura trouvé une version (demandé par une autre application).
    update_when_found: bool,
    pub toast: Option<(String, Instant)>,
    /// Défilement de la liste, en pixels, et la place qu'elle prend (mesurée au dernier dessin).
    pub scroll: f32,
    pub content_h: f32,
    /// La partie de la fenêtre où la liste défile (entre la barre de titre et le pied).
    pub view: Rect,
    /// Le haut et le bas de chaque carte dans la liste (sans le défilement), pour la montrer (`reveal`).
    cards: [(f32, f32); COUNT],
    /// The application whose removal is being confirmed (dialog open).
    pub confirm: Option<usize>,
    /// The list of languages is open; and the language chosen here (None: Windows' language).
    pub lang_open: bool,
    pub lang_choice: Option<plume_ui::lang::Lang>,
    /// What Windows opens the app's file types with (None: the app is not installed, or opens no files).
    pub defaults: [Option<plume_defaults::State>; COUNT],
    /// The first "Set as default": what Windows will ask, explained before its page opens (dialog open).
    pub explain: Option<usize>,
    /// The app registering its file types (its pill says "Opening…").
    pub defaulting: Option<usize>,
    /// The last Default apps page opened (with PLUME_DEFAULTS_ROOT, the tests: only noted, never opened).
    pub settings_link: Option<String>,
    /// L'écran des nouveautés, quand il est ouvert ; ce qu'il montre ; et la place de son image.
    pub screen: Option<Screen>,
    pub news: Option<News>,
    pub news_gen: u64,
    pub slide_rect: Rect,
    /// The screen's video, from its first click until the screen closes; the volume and mute chosen for it (kept while
    /// the window is open); the number of the last download started.
    pub video: Option<crate::video_slide::VideoSlide>,
    pub video_sound: (f64, bool),
    pub video_number: u64,
    /// La version dont l'écran s'ouvrira dès que ses textes seront là.
    pub news_wanted: Option<String>,
    /// Une version a déjà été proposée par l'écran depuis l'ouverture de la fenêtre.
    pub offered: bool,
    /// Fenêtre ouverte par `--startup` : elle se ferme quand la personne a répondu.
    pub from_startup: bool,
    /// L'interrupteur « au démarrage de Windows », et s'il y a lieu de le montrer (pas pour un build de développement).
    pub startup_on: bool,
    pub can_startup: bool,
    /// The tab that shows, the page of Settings last chosen, the pages (a page leaves its slot for the time of a
    /// call), each tab's scrolling, and the question a page asks.
    pub tab: Tab,
    pub sub: usize,
    pub pages: [Option<Box<dyn Page>>; pages::COUNT],
    scrolls: [f32; 3],
    pub asking: Option<Ask>,
    /// The app whose card menu is open, the button it hangs from, and its lines as they were when it opened
    /// (card_menu.rs); the last data folder opened from it (tests: only noted).
    pub menu: Option<usize>,
    pub menu_anchor: Rect,
    pub menu_lines_now: Vec<crate::card_menu::Line>,
    pub opened: Option<String>,
    /// The first-launch screen, while it shows (welcome.rs).
    pub welcome: Option<crate::welcome::Welcome>,
    /// The "Report a problem" dialog, while it is open, and what its buttons did in a test window (report.rs).
    pub report: Option<crate::report::Dialog>,
    #[cfg_attr(not(feature = "test-hook"), allow(dead_code))]
    pub report_log: Vec<serde_json::Value>,
    /// The Plume apps still running the version before an update (stale.rs).
    pub stale: crate::stale::Status,
}

/// Comment la fenêtre a été ouverte.
#[derive(Default)]
pub struct Start {
    /// La mise à jour vient de se finir (la nouvelle version se relance elle-même).
    pub updated: bool,
    /// Le bouton « Mettre à jour » d'une autre application.
    pub update_now: bool,
    /// Le démarrage de Windows.
    pub found: Option<startup::Found>,
}

/// Décode un PNG intégré au programme en image prête pour Direct2D.
fn png(wic: &IWICImagingFactory, bytes: &'static [u8]) -> Option<IWICBitmapSource> {
    unsafe {
        let stream = wic.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let decoder = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad).ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&frame, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
        conv.cast::<IWICBitmapSource>().ok()
    }
}

/// "Update", once version `offered` was found: asks for the release, downloads its installer, runs it. The release
/// the API gives must be the version offered and newer than this one (minutes after a release, the API can still
/// name the version before; a "latest" moved back must never take the suite down). `before` is the kept installer
/// read before anything ran: it becomes the one of the version before (`keep`) only once the update has worked.
fn run_update(
    offered: &str,
    latest: impl FnOnce() -> Result<plume_update::Release, String>,
    download: impl FnOnce(&plume_update::Release) -> Result<std::path::PathBuf, String>,
    install: impl FnOnce(&std::path::Path) -> Result<(), String>,
    before: Option<Vec<u8>>,
    keep: impl FnOnce(&[u8], &str),
) -> Result<(), String> {
    let rel = latest()?;
    let same = !plume_update::newer(&rel.tag, offered) && !plume_update::newer(offered, &rel.tag);
    if !same || !plume_update::newer(&rel.tag, plume_update::VERSION) {
        return Err(fill(tr("version {v} is not ready to download yet. Try again in a few minutes"), &[("v", offered.trim_start_matches('v'))]));
    }
    let file = download(&rel)?;
    install(&file)?;
    // (Settings › Repair › Go back)
    if let Some(bytes) = before {
        keep(&bytes, &rel.tag);
    }
    Ok(())
}

/// La vérification des mises à jour n'a de sens que pour la suite installée (ou un serveur d'essai local).
pub fn checks_updates() -> bool {
    apps::running_installed() || std::env::var_os("PLUME_UPDATE_FEED").is_some()
}

impl Hub {
    pub fn new(win: Window, gfx: Rc<Gfx>, theme: Theme, s: &'static Strings, start: Start) -> Hub {
        // read before startup::sync(): a start removed elsewhere before the first launch is not a sign of earlier use
        let traces = crate::welcome::traces();
        let mut h = Hub {
            win,
            gfx,
            theme,
            s,
            hits: Hits::default(),
            hover: None,
            pressed: None,
            installed: [false; COUNT],
            busy: None,
            upd: if checks_updates() { Upd::Checking } else { Upd::Dev },
            update_when_found: start.update_now,
            toast: None,
            scroll: 0.0,
            content_h: 0.0,
            view: rect(0.0, 0.0, 0.0, 0.0),
            cards: [(0.0, 0.0); COUNT],
            confirm: None,
            lang_open: false,
            lang_choice: std::fs::read_to_string(crate::apps::data_dir().join("settings.json")).ok().and_then(|c| plume_ui::lang::chosen_in(&c)),
            defaults: [None; COUNT],
            explain: None,
            defaulting: None,
            settings_link: None,
            screen: None,
            news: None,
            news_gen: 0,
            slide_rect: rect(0.0, 0.0, 0.0, 0.0),
            video: None,
            video_sound: (1.0, false),
            video_number: 0,
            news_wanted: None,
            offered: false,
            from_startup: false,
            // (a start added or removed in Plume Task meanwhile counts)
            startup_on: startup::sync(),
            can_startup: startup::can_register(),
            tab: Tab::Apps,
            sub: 0,
            pages: pages::all(),
            scrolls: [0.0; 3],
            asking: None,
            menu: None,
            menu_anchor: rect(0.0, 0.0, 0.0, 0.0),
            menu_lines_now: Vec::new(),
            opened: None,
            welcome: None,
            report: None,
            report_log: Vec::new(),
            stale: Default::default(),
        };
        h.refresh();
        // the apps an update left on their old program (also right after an update: `--updated`)
        h.stale_check();
        // the first launch on this PC: the welcome screen first (never at Windows start-up, after an update, or when
        // another app asks for the update)
        if start.found.is_none()
            && !start.updated
            && !start.update_now
            && crate::welcome::allowed()
            && crate::welcome::first_launch(&traces, plume_update::VERSION)
        {
            h.open_welcome();
        }
        match start.found {
            Some(found) => h.show_found(found),
            None if start.updated => {
                h.upd = Upd::Done;
                h.after_update(true);
            }
            None if h.upd == Upd::Checking => {
                h.after_update(false);
                h.check();
            }
            None => {}
        }
        h
    }

    pub fn refresh(&mut self) {
        let root = plume_defaults::Root::from_env();
        for (i, app) in ALL.iter().enumerate() {
            self.installed[i] = app.installed();
            self.defaults[i] = app.defaults().filter(|_| self.installed[i]).map(|spec| plume_defaults::state(spec, &root));
        }
    }

    /// The app claims its file types (`--register-defaults`), then Windows' Default apps page opens on it: only
    /// the user can make it the default there ("Set default").
    fn set_default(&mut self, i: usize, cx: &mut Cx) {
        // (the app's program may be the one an installer is writing)
        if self.defaulting.is_some() || self.installing() {
            return;
        }
        let Some(turn) = apps::installer_turn() else { return };
        self.defaulting = Some(i);
        cx.repaint();
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let r = apps::run_app(ALL[i], &["--register-defaults"]);
            drop(turn);
            sender.send(move |h, cx| {
                if let Some(hub) = h.as_any().downcast_mut::<Hub>() {
                    hub.defaulting = None;
                    let s = hub.s;
                    match (r, ALL[i].defaults()) {
                        (Ok(0), Some(spec)) => {
                            let link = spec.settings_link();
                            // the tests write under a test key: Windows' page would show the real state, so it stays shut
                            if !plume_defaults::Root::from_env().is_test() {
                                hub.win.open(&link);
                            }
                            hub.settings_link = Some(link);
                            hub.say(s.default_opened.to_string(), cx);
                        }
                        (Ok(code), _) => hub.say(fill(s.failed, &[("e", &code.to_string())]), cx),
                        (Err(e), _) => hub.say(fill(s.failed, &[("e", &e)]), cx),
                    }
                    hub.refresh();
                    cx.repaint();
                }
            });
        });
    }

    /// Fait défiler la liste pour que la carte de l'application `i` soit entièrement visible.
    #[cfg_attr(not(feature = "test-hook"), allow(dead_code))]
    pub fn reveal(&mut self, i: usize) {
        let (top, bottom) = self.cards[i];
        let h = self.view.h;
        if top - 16.0 < self.scroll {
            self.scroll = top - 16.0;
        } else if bottom + 16.0 > self.scroll + h {
            self.scroll = bottom + 16.0 - h;
        }
        self.clamp_scroll();
    }

    pub fn clamp_scroll(&mut self) {
        self.scroll = self.scroll.clamp(0.0, (self.content_h - self.view.h).max(0.0));
    }

    pub fn say(&mut self, text: String, cx: &mut Cx) {
        self.toast = Some((text, Instant::now()));
        cx.timer(TOAST_TIMER, Some(500));
        cx.repaint();
    }

    // ───────────────────────── mises à jour ─────────────────────────

    /// An installer started here runs (an app installed or removed, an update, a repair): nothing else may start one.
    pub fn installing(&self) -> bool {
        self.busy.is_some() || matches!(self.upd, Upd::Downloading(..) | Upd::Installing) || apps::installer_running()
    }

    pub fn check(&mut self) {
        // an update under way (or just done) keeps its line: a new check could offer "Update" again meanwhile
        if matches!(self.upd, Upd::Downloading(..) | Upd::Installing | Upd::Done) {
            return;
        }
        if !checks_updates() {
            self.upd = Upd::Dev;
            return;
        }
        self.upd = Upd::Checking;
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let found = plume_update::latest_tag().map(|(tag, _)| tag);
            sender.send(move |h, cx| {
                if let Some(hub) = h.as_any().downcast_mut::<Hub>() {
                    hub.upd = match found {
                        Ok(tag) if plume_update::newer(&tag, plume_update::VERSION) => Upd::Available(tag),
                        Ok(_) => Upd::UpToDate,
                        Err(_) => Upd::Offline,
                    };
                    if let Upd::Available(tag) = hub.upd.clone() {
                        hub.offer(&tag);
                    }
                    if hub.update_when_found && matches!(hub.upd, Upd::Available(_)) {
                        hub.update_when_found = false;
                        hub.update();
                    }
                    cx.repaint();
                }
            });
        });
    }

    /// Une autre application de la suite demande la mise à jour (« Mettre à jour » de sa barre).
    pub fn update_requested(&mut self) {
        match self.upd {
            Upd::Available(_) => self.update(),
            Upd::Downloading(..) | Upd::Installing | Upd::Done => {}
            _ => {
                self.update_when_found = true;
                self.check();
            }
        }
    }

    pub fn update(&mut self) {
        let tag = match &self.upd {
            Upd::Available(t) => t.clone(),
            _ => return,
        };
        // one installer at a time (an app's card, Repair)
        if self.busy.is_some() {
            return;
        }
        let Some(turn) = apps::installer_turn() else { return };
        self.upd = Upd::Downloading(tag.clone(), 0);
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let _turn = turn;
            let show = |upd: Upd| {
                sender.send(move |h, cx| {
                    if let Some(hub) = h.as_any().downcast_mut::<Hub>() {
                        hub.upd = upd;
                        cx.repaint();
                    }
                });
            };
            let result = run_update(
                &tag,
                plume_update::latest,
                |rel| {
                    let asset = rel.asset.as_ref().ok_or("no installer in this release")?;
                    plume_update::download(asset, &rel.tag, &apps::data_dir().join("updates"), &mut |p| show(Upd::Downloading(rel.tag.clone(), p)))
                },
                |file| {
                    show(Upd::Installing);
                    plume_update::install(file)
                },
                std::fs::read(apps::setup()).ok(),
                |before, new_tag| {
                    let _ = pages::repair_core::keep_previous(before, new_tag);
                },
            );
            match result {
                Ok(()) => sender.send(|h, cx| {
                    if let Some(hub) = h.as_any().downcast_mut::<Hub>() {
                        hub.upd = Upd::Done;
                        hub.refresh();
                        cx.repaint();
                        // la nouvelle Plume Suite prend la place de celle-ci
                        if apps::running_installed() {
                            hub.restart(cx);
                        }
                    }
                }),
                Err(e) => sender.send(move |h, cx| {
                    if let Some(hub) = h.as_any().downcast_mut::<Hub>() {
                        hub.upd = Upd::Failed(e);
                        cx.repaint();
                    }
                }),
            };
        });
    }

    /// Relance la nouvelle version une fois cette fenêtre fermée.
    fn restart(&mut self, cx: &mut Cx) {
        use std::os::windows::process::CommandExt;
        let exe = apps::suite_exe();
        let _ = std::process::Command::new("cmd")
            .raw_arg(format!("/c ping -n 2 127.0.0.1 >nul & start \"\" \"{}\" --updated", exe.display()))
            .current_dir(apps::install_dir())
            .creation_flags(0x0800_0000)
            .spawn();
        cx.after(|w| w.close());
    }

    // ───────────────────────── applications ─────────────────────────

    fn run(&mut self, i: usize, install: bool, cx: &mut Cx) {
        // one installer at a time: not during an update or a repair either
        if self.installing() {
            return;
        }
        let Some(turn) = apps::installer_turn() else { return };
        self.busy = Some((i, install));
        cx.repaint();
        let key = ALL[i].key();
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let r = apps::run_setup(&[if install { "--install" } else { "--uninstall" }, key]);
            drop(turn);
            sender.send(move |h, cx| {
                if let Some(hub) = h.as_any().downcast_mut::<Hub>() {
                    hub.busy = None;
                    hub.refresh();
                    let s = hub.s;
                    match r {
                        // Plume FEx ouvre maintenant les dossiers : on le dit, avec le moyen de revenir en arrière
                        Ok(0) if install && ALL[i] == apps::App::Fex => hub.say(s.fex_default.to_string(), cx),
                        Ok(0) => {}
                        // 1 : l'utilisateur a renoncé (désinstallation de Plume Web)
                        Ok(1) if !install => {}
                        // 4 : l'appli est encore ouverte ; 6 : Plume Notepad remplace encore le Bloc-notes. L'installeur
                        // vient de le dire dans son propre message : pas de second « erreur 4 » ici
                        Ok(4 | 6) if !install => {}
                        Ok(code) => hub.say(fill(s.failed, &[("e", &code.to_string())]), cx),
                        Err(e) if e == "missing-setup" => hub.say(s.missing_setup.to_string(), cx),
                        Err(e) => hub.say(fill(s.failed, &[("e", &e)]), cx),
                    }
                    cx.repaint();
                }
            });
        });
    }

    fn act(&mut self, id: Id, cx: &mut Cx) {
        match id {
            Id::Min => cx.after(|w| w.minimize()),
            Id::Max => cx.after(|w| w.toggle_maximize()),
            Id::Close => cx.after(|w| w.close()),
            Id::Install(i) => self.run(i, true, cx),
            Id::Open(i) => {
                if !apps::open(ALL[i]) {
                    let s = self.s;
                    self.say(fill(s.failed, &[("e", "open")]), cx);
                }
            }
            Id::Remove(i) => {
                // Plume Web pose ses propres questions (garder ou non les favoris, l'historique…)
                if ALL[i] == App::Web {
                    return self.run(i, false, cx);
                }
                self.confirm = Some(i);
            }
            Id::SetDefault(i) => {
                // the first time, what Windows will ask is said before its page opens
                if apps::defaults_explained() {
                    self.set_default(i, cx);
                } else {
                    self.explain = Some(i);
                }
            }
            Id::More(i) => self.toggle_menu(i),
            Id::MenuLine(k) => self.menu_act(k, cx),
            Id::MenuDim => self.menu = None,
            Id::Tab(i) => self.show_tab([Tab::Apps, Tab::Today, Tab::Settings][i.min(2)], self.sub, cx),
            Id::Sub(i) => self.show_tab(Tab::Settings, i, cx),
            Id::GetStarted => self.welcome_done(cx),
            Id::ReportSend | Id::ReportProblem | Id::ReportIdea | Id::ReportCopy | Id::ReportSave | Id::ReportDiscord | Id::ReportClose => {
                self.report_act(id, cx)
            }
            Id::Stale => self.stale_restart(cx),
            Id::Page(n) if self.welcome.is_some() => self.welcome_act(n, cx),
            Id::Page(n) => {
                if let Some(k) = self.page_now() {
                    self.with_page(k, cx, |page, hub, cx| page.act(n, hub, cx));
                }
            }
            Id::DialogOk => {
                if let Some(a) = self.asking.take() {
                    if let Some(k) = self.page_now() {
                        self.with_page(k, cx, |page, hub, cx| page.act(a.n, hub, cx));
                    }
                } else if let Some(i) = self.explain.take() {
                    apps::set_defaults_explained();
                    self.set_default(i, cx);
                } else if let Some(i) = self.confirm.take() {
                    self.run(i, false, cx);
                }
            }
            Id::DialogCancel => {
                self.confirm = None;
                self.explain = None;
                self.asking = None;
            }
            Id::DialogDim | Id::Slide => {}
            Id::Language => self.lang_open = !self.lang_open,
            Id::LangDim => self.lang_open = false,
            Id::Lang(i) => {
                // kept for every Plume app (they read it when they open), and this window speaks it at once
                let choice = i.checked_sub(1).and_then(|k| plume_ui::lang::ALL.get(k)).map(|l| l.0);
                let code = choice.map_or("system", |l| l.code());
                pages::set_setting("lang", code.into());
                plume_ui::lang::choose(code);
                self.lang_choice = choice;
                self.s = crate::i18n::strings(matches!(plume_ui::lang::current(), plume_ui::lang::Lang::Fr));
                self.lang_open = false;
            }
            Id::Update => match self.upd {
                Upd::Failed(_) => {
                    self.check();
                    self.update_when_found = true;
                }
                _ => self.update(),
            },
            Id::Check => self.check(),
            Id::Startup => {
                self.startup_on = !self.startup_on;
                startup::set(self.startup_on);
            }
            Id::WhatsNew => self.whats_new(cx),
            Id::Later | Id::Skip | Id::GotIt | Id::Back | Id::Prev | Id::Next | Id::Dot(_) | Id::FullNotes | Id::Missed | Id::MissedMore => {
                self.screen_act(id, cx)
            }
            Id::VideoPlay | Id::VideoMute | Id::VideoLarge | Id::VideoStage => self.video_act(id, cx),
            // (dragged from the press: video_slide.rs)
            Id::VideoSeek | Id::VideoVolume => {}
            Id::Site => {
                self.win.open(SITE);
            }
            Id::Notes => {
                // the notes of the version installed, on the site
                self.win.open(&plume_update::whatsnew::notes_page(env!("CARGO_PKG_VERSION")));
            }
        }
        cx.repaint();
    }

    // ───────────────────────── pages ─────────────────────────

    /// The page that shows (its place in `pages`), when the tab is not the list of apps.
    pub fn page_now(&self) -> Option<usize> {
        match self.tab {
            Tab::Apps => None,
            Tab::Today => Some(pages::TODAY),
            Tab::Settings => Some(pages::LOOK + self.sub.min(3)),
        }
    }

    /// Runs `f` on the page `k`, taken out of its slot for that time (so the page can use the window).
    pub fn with_page<R>(&mut self, k: usize, cx: &mut Cx, f: impl FnOnce(&mut dyn Page, &mut Hub, &mut Cx) -> R) -> Option<R> {
        let mut page = self.pages.get_mut(k)?.take()?;
        let r = f(page.as_mut(), self, cx);
        self.pages[k] = Some(page);
        Some(r)
    }

    /// Shows a tab (and, for Settings, one of its pages): each tab keeps its scrolling.
    pub fn show_tab(&mut self, tab: Tab, sub: usize, cx: &mut Cx) {
        let sub = sub.min(3);
        if (tab, sub) != (self.tab, self.sub)
            && let Some(k) = self.page_now()
        {
            self.with_page(k, cx, |page, hub, cx| page.hidden(hub, cx));
        }
        self.scrolls[self.tab as usize] = self.scroll;
        self.scroll = if tab == Tab::Settings && sub != self.sub { 0.0 } else { self.scrolls[tab as usize] };
        self.tab = tab;
        self.sub = sub;
        self.lang_open = false;
        self.menu = None;
        self.hover = None;
        if let Some(k) = self.page_now() {
            self.with_page(k, cx, |page, hub, cx| page.shown(hub, cx));
        }
        cx.repaint();
    }

    /// A clickable place of the page that shows (only the part of the page that is in view).
    pub fn page_hit(&mut self, r: Rect, n: u16) {
        if r.bottom() > self.view.y && r.y < self.view.bottom() {
            self.hits.add(r, Id::Page(n));
        }
    }

    /// The pointer is on the place `n` of the page; and it is held down there.
    pub fn hot(&self, n: u16) -> bool {
        self.hover == Some(Id::Page(n))
    }

    pub fn down(&self, n: u16) -> bool {
        self.hot(n) && self.pressed == Some(Id::Page(n))
    }

    /// The rounded panel every block of a page sits on.
    pub fn card(&self, c: &mut Canvas, r: Rect) {
        c.fill_round(r, 18.0, self.theme.card);
        c.stroke_round(r, 18.0, self.theme.sep, 1.0);
    }

    /// A button of the page (`n` None: shown, not clickable).
    pub fn page_button(&mut self, c: &mut Canvas, r: Rect, label: &str, primary: bool, n: Option<u16>) {
        self.button(c, r, label, primary, n.map(Id::Page));
    }

    /// A switch and its text, clickable as the place `n` of the page. Returns the width taken (height: 24).
    pub fn toggle(&mut self, c: &mut Canvas, x: f32, y: f32, label: &str, on: bool, n: u16) -> f32 {
        let t = self.theme.clone();
        let lw = c.text_width(label, Font::Body);
        let hot = self.hot(n);
        let pill = rect(x, y + 2.0, 36.0, 20.0);
        let base = if on { t.accent } else { t.solid2.mix(t.t1, 0.18) };
        c.fill_round(pill, 10.0, if hot { base.mix(Color::hex(0xffffff), 0.1) } else { base });
        c.fill_round(rect(if on { pill.right() - 18.0 } else { pill.x + 2.0 }, pill.y + 2.0, 16.0, 16.0), 8.0, Color::hex(0xffffff));
        c.text(label, rect(x + 46.0, y, lw + 4.0, 24.0), Font::Body, if hot { t.t1 } else { t.t2 }, Align::Left);
        self.page_hit(rect(x, y, 46.0 + lw, 24.0), n);
        46.0 + lw
    }

    /// Opens a dialog over the window: `text` is a title, an empty line, then the explanation; OK (red when
    /// `danger`) clicks the place `n` of the page, Cancel and Esc close it.
    pub fn ask(&mut self, text: String, ok: &str, danger: bool, n: u16) {
        self.asking = Some(Ask { text, ok: ok.to_string(), danger, n });
    }

    /// The tab's title, the pages of Settings, then the page itself, scrolling between the title bar and the foot.
    fn paint_tab(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let t = self.theme.clone();
        self.view = rect(0.0, m::TITLE_H, cx.w, (cx.h - m::TITLE_H - FOOT_H).max(0.0));
        self.clamp_scroll();
        let top = m::TITLE_H - self.scroll;
        let cw = (cx.w - 64.0).clamp(300.0, 1100.0);
        let x = (cx.w - cw) / 2.0;
        c.clip(self.view);
        let mut y = top + 30.0;
        let title = if self.tab == Tab::Today { tr("Today") } else { tr("Settings") };
        c.text(title, rect(x, y, cw, 34.0), Font::Hero, t.t1, Align::Left);
        y += 52.0;
        if self.tab == Tab::Settings {
            // the pages of Settings: chips, on more lines when the window is narrow
            let (mut px, mut py) = (x, y);
            for (i, name) in [tr("Appearance"), tr("Startup and shortcuts"), tr("Move to another PC"), tr("Repair")].into_iter().enumerate() {
                let pw = c.text_width(name, Font::BodyBold) + 28.0;
                if px + pw > x + cw && px > x {
                    px = x;
                    py += 40.0;
                }
                let r = rect(px, py, pw, 32.0);
                let (on, hot) = (i == self.sub, self.hover == Some(Id::Sub(i)));
                c.fill_round(
                    r,
                    16.0,
                    if on {
                        t.accent
                    } else if hot {
                        t.fill2
                    } else {
                        t.fill
                    },
                );
                c.text(name, r, Font::BodyBold, if on { Color::hex(0xffffff) } else { t.t1 }, Align::Center);
                if r.y >= self.view.y && r.bottom() <= self.view.bottom() {
                    self.hits.add(r, Id::Sub(i));
                }
                px += pw + 8.0;
            }
            y = py + 32.0 + 22.0;
        }
        if let Some(k) = self.page_now()
            && let Some(mut page) = self.pages[k].take()
        {
            y += page.paint(self, c, x, y, cw);
            self.pages[k] = Some(page);
        }
        y += 30.0;
        c.unclip();
        self.content_h = y - top;
        self.paint_scrollbar(c, cx);
    }

    /// The scroll bar, when everything does not fit.
    pub fn paint_scrollbar(&self, c: &mut Canvas, cx: &PaintCx) {
        if self.content_h > self.view.h + 1.0 {
            let track = self.view.inset_xy(0.0, 6.0);
            let h = (track.h * self.view.h / self.content_h).max(36.0);
            let at = track.y + (track.h - h) * self.scroll / (self.content_h - self.view.h);
            c.fill_round(rect(cx.w - 9.0, at, 5.0, h), 2.5, self.theme.t3.fade(0.45));
        }
    }

    // ───────────────────────── dessin ─────────────────────────

    pub fn button(&mut self, c: &mut Canvas, r: Rect, label: &str, primary: bool, id: Option<Id>) {
        let t = &self.theme;
        let hot = id.is_some() && self.hover == id;
        let down = hot && self.pressed == id;
        let fill = match (primary, id.is_some()) {
            (true, true) if down => t.accent.mix(Color::hex(0), 0.18),
            (true, true) if hot => t.accent.mix(Color::hex(0xffffff), 0.1),
            (true, true) => t.accent,
            (_, false) => t.fill,
            (false, true) if hot => t.fill2,
            (false, true) => t.fill,
        };
        c.fill_round(r, r.h / 2.0, fill);
        let ink = match (primary, id.is_some()) {
            (true, true) => Color::hex(0xffffff),
            (_, false) => t.t3,
            (false, true) => t.t1,
        };
        c.text(label, r, Font::BodyBold, ink, Align::Center);
        if let Some(id) = id {
            let scrolled = matches!(id, Id::Install(_) | Id::Open(_) | Id::Remove(_) | Id::SetDefault(_) | Id::Update | Id::WhatsNew | Id::Page(_) | Id::Stale);
            if !scrolled || (r.y >= self.view.y && r.bottom() <= self.view.bottom()) {
                self.hits.add(r, id);
            }
        }
    }

    pub fn logo(&mut self, c: &mut Canvas, k: usize, r: Rect) {
        let wic = self.gfx.wic.clone();
        c.image(100 + k as u64, r, 1.0, || png(&wic, LOGOS[k]));
    }

    fn paint_head(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let t = self.theme.clone();
        let w = cx.w;
        c.gradient_v(rect(0.0, 0.0, w, m::TITLE_H), t.hdr1, t.hdr2);
        self.logo(c, SUITE_LOGO, rect(14.0, (m::TITLE_H - 18.0) / 2.0, 18.0, 18.0));
        let cap_x = w - 3.0 * m::CAPTION_W;
        // the tabs, after the title (which gives way to them in a narrow window); not over the what's new screen
        let names = [tr("Apps"), tr("Today"), tr("Settings")];
        let widths = names.map(|n| c.text_width(n, Font::BodyBold) + 26.0);
        let tabs_w = widths.iter().sum::<f32>() + 8.0;
        let title_w = c.text_width(self.s.title, Font::BodyBold);
        let tabs = self.screen.is_none() && self.welcome.is_none();
        let titled = !tabs || 40.0 + title_w + 22.0 + tabs_w <= cap_x - 12.0;
        if titled {
            c.text(self.s.title, rect(40.0, 0.0, title_w + 8.0, m::TITLE_H), Font::BodyBold, if cx.active { t.t1 } else { t.t3 }, Align::Left);
        }
        let mut tx = if titled { 40.0 + title_w + 22.0 } else { 40.0 };
        for (i, name) in names.into_iter().enumerate().filter(|_| tabs) {
            let r = rect(tx, (m::TITLE_H - 28.0) / 2.0, widths[i], 28.0);
            if r.right() > cap_x - 8.0 {
                break;
            }
            let (on, hot) = (self.tab as usize == i, self.hover == Some(Id::Tab(i)));
            if on || hot {
                c.fill_round(r, 14.0, if on { t.fill2 } else { t.hover });
            }
            c.text(name, r, Font::BodyBold, if on && cx.active { t.t1 } else { t.t2 }, Align::Center);
            self.hits.add(r, Id::Tab(i));
            tx += widths[i] + 4.0;
        }
        let glyphs = [(Id::Min, '\u{E921}'), (Id::Max, if cx.maximized { '\u{E923}' } else { '\u{E922}' }), (Id::Close, '\u{E8BB}')];
        for (k, (id, glyph)) in glyphs.into_iter().enumerate() {
            let r = rect(cap_x + k as f32 * m::CAPTION_W, 0.0, m::CAPTION_W, m::TITLE_H - 8.0);
            let hot = self.hover == Some(id) || self.pressed == Some(id);
            if hot {
                c.fill(r, if id == Id::Close { t.close_hover } else { t.hover });
            }
            let ink = match (id == Id::Close && hot, cx.active) {
                (true, _) => Color::hex(0xffffff),
                (false, true) => t.t1,
                (false, false) => t.t3,
            };
            c.glyph(glyph, r, ink);
            self.hits.add(r, id);
        }
    }

    /// La carte des mises à jour, quand il y a quelque chose à dire. Rend sa hauteur (0 : rien).
    fn paint_update(&mut self, c: &mut Canvas, x: f32, y: f32, cw: f32) -> f32 {
        let t = self.theme.clone();
        let s = self.s;
        let (title, sub, button): (String, String, Option<(&str, Id)>) = match &self.upd {
            Upd::Available(v) => (fill(s.available, &[("v", v.trim_start_matches('v'))]), s.available_sub.into(), Some((s.update_all, Id::Update))),
            Upd::Downloading(v, p) => (fill(s.downloading, &[("v", v.trim_start_matches('v')), ("p", &p.to_string())]), s.available_sub.into(), None),
            Upd::Installing => (s.updating.into(), s.available_sub.into(), None),
            Upd::Done => (fill(s.up_to_date, &[("v", plume_update::VERSION)]), s.updated.into(), None),
            Upd::Failed(e) => (fill(s.update_failed, &[("e", e)]), String::new(), Some((s.retry, Id::Update))),
            _ => return 0.0,
        };
        let card = rect(x, y, cw, 76.0);
        c.fill_round(card, 16.0, t.accent.fade(if t.dark { 0.16 } else { 0.1 }));
        c.stroke_round(card, 16.0, t.accent.fade(0.45), 1.0);
        // les nouveautés de la version, à côté du bouton (pas dans une fenêtre étroite : le lien du pied de fenêtre y mène)
        let more = matches!(self.upd, Upd::Available(_)) && cw >= 640.0;
        let more_w = if more { c.text_width(s.whats_new, Font::BodyBold) + 40.0 + 10.0 } else { 0.0 };
        let text_w = cw - 40.0 - if button.is_some() { 190.0 + more_w } else { 0.0 };
        c.text(&title, rect(x + 20.0, y + 14.0, text_w, 22.0), Font::Title, t.t1, Align::Left);
        c.text(&sub, rect(x + 20.0, y + 40.0, text_w, 20.0), Font::Small, t.t2, Align::Left);
        if let Some((label, id)) = button {
            let bw = c.text_width(label, Font::BodyBold) + 40.0;
            // (not while an app's card or Repair runs the installer)
            let id = (!self.installing()).then_some(id);
            self.button(c, rect(card.right() - 20.0 - bw, y + 21.0, bw, 34.0), label, true, id);
            if more {
                self.button(c, rect(card.right() - 20.0 - bw - more_w, y + 21.0, more_w - 10.0, 34.0), s.whats_new, false, Some(Id::WhatsNew));
            }
        }
        if let Upd::Downloading(_, p) = self.upd {
            let bar = rect(x + 20.0, card.bottom() - 10.0, cw - 40.0, 4.0);
            c.fill_round(bar, 2.0, t.fill);
            c.fill_round(rect(bar.x, bar.y, bar.w * p as f32 / 100.0, bar.h), 2.0, t.accent);
        }
        card.h + 18.0
    }

    fn paint_app(&mut self, c: &mut Canvas, i: usize, card: Rect) {
        let t = self.theme.clone();
        let s = self.s;
        let app = ALL[i];
        let hot = matches!(self.hover, Some(Id::Install(k) | Id::Open(k) | Id::Remove(k) | Id::SetDefault(k) | Id::More(k)) if k == i);
        c.fill_round(card, 18.0, if hot { t.card.mix(t.t1, 0.03) } else { t.card });
        c.stroke_round(card, 18.0, t.sep, 1.0);
        self.logo(c, i, rect(card.x + 20.0, card.y + 20.0, 56.0, 56.0));
        let x = card.x + 96.0;
        let text_w = (card.right() - 20.0 - x).max(60.0);
        // le nom et l'état
        let installed = self.installed[i];
        let name_w = c.text_width(app.name(), Font::Large).min(text_w);
        c.text(app.name(), rect(x, card.y + 16.0, text_w, 24.0), Font::Large, t.t1, Align::Left);
        let broken = app.broken_why(s).filter(|_| app.available());
        let state = match (installed, app.available()) {
            (true, _) if broken.is_some() => None,
            (true, _) => Some((s.installed, t.green)),
            (false, true) => Some((s.not_installed, t.t3)),
            (false, false) => Some((s.coming_soon, t.accent)),
        };
        // en panne : la pastille rouge, à la place de « Installed », et avant l'installation à côté de « Not installed »
        let pills = [broken.map(|_| (s.broken, t.red)), state];
        let mut px = x + name_w + 12.0;
        for (label, ink) in pills.into_iter().flatten() {
            let pw = c.text_width(label, Font::SmallBold) + 18.0;
            if px + pw <= x + text_w {
                let pill = rect(px, card.y + 18.0, pw, 20.0);
                c.fill_round(pill, 10.0, ink.fade(0.16));
                c.text(label, pill, Font::SmallBold, ink, Align::Center);
                px += pw + 6.0;
            }
        }
        // ce que fait l'application, sur deux lignes au plus
        let desc = rect(x, card.y + 44.0, text_w, 38.0);
        c.clip(desc);
        // une application qui en demande une autre le dit tant qu'elle n'est pas installée
        let needs: Vec<&str> = app.needs().iter().filter(|n| !self.installed[**n as usize]).map(|n| n.name()).collect();
        let text = if installed || needs.is_empty() {
            s.desc[i].to_string()
        } else {
            format!("{} {}", s.desc[i], fill(s.installs_too, &[("apps", &needs.join(", "))]))
        };
        match broken {
            // ce que fait l'application sur une ligne, puis ce qui ne marche pas
            Some(why) => {
                c.text(&text, rect(desc.x, desc.y - 1.0, desc.w, 17.0), Font::Small, t.t2, Align::Left);
                c.text(why, rect(desc.x, desc.y + 16.0, desc.w, 17.0), Font::Small, t.red, Align::Left);
            }
            None => c.text_block(&text, desc, Font::Small, t.t2),
        }
        c.unclip();
        // en bas à droite, les boutons
        let mut right = card.right() - 20.0;
        let by = card.bottom() - 20.0 - 32.0;
        match self.busy {
            Some((k, install)) if k == i => {
                let label = if install { s.installing } else { s.removing };
                let bw = c.text_width(label, Font::BodyBold) + 40.0;
                self.button(c, rect(right - bw, by, bw, 32.0), label, true, None);
            }
            // pas encore dans cette version : ni bouton ni installation
            _ if !installed && !app.available() => {}
            _ => {
                // an app installing or being removed, an update, a repair: no other installer can start
                let others_busy = self.installing();
                let (label, id) = if installed { (s.open, Id::Open(i)) } else { (s.install, Id::Install(i)) };
                let bw = (c.text_width(label, Font::BodyBold) + 40.0).max(96.0);
                let enabled = !(others_busy && !installed);
                self.button(c, rect(right - bw, by, bw, 32.0), label, true, enabled.then_some(id));
                right -= bw;
                if installed {
                    let rw = c.text_width(s.remove, Font::BodyBold) + 32.0;
                    self.button(c, rect(right - 10.0 - rw, by, rw, 32.0), s.remove, false, (!others_busy).then_some(Id::Remove(i)));
                    right -= 10.0 + rw;
                    // the three dots of its menu (desktop, start with Windows, data folder), left of Remove
                    self.paint_more(c, i, rect(right - 10.0 - 32.0, by, 32.0, 32.0));
                    right -= 10.0 + 32.0;
                }
                // bottom left, under the logo: Windows opens its files with it, or the way to ask for it
                if let Some(state) = self.defaults[i] {
                    let left = card.x + 20.0;
                    if state == plume_defaults::State::Default {
                        let pw = c.text_width(s.is_default, Font::BodyBold) + 32.0;
                        if left + pw + 10.0 <= right {
                            let pill = rect(left, by, pw, 32.0);
                            c.fill_round(pill, 16.0, t.green.fade(0.16));
                            c.text(s.is_default, pill, Font::BodyBold, t.green, Align::Center);
                        }
                    } else {
                        let opening = self.defaulting == Some(i);
                        let label = if opening { s.opening } else { s.set_default };
                        let pw = c.text_width(label, Font::BodyBold) + 32.0;
                        if left + pw + 10.0 <= right {
                            let id = (!opening && self.defaulting.is_none() && !others_busy).then_some(Id::SetDefault(i));
                            self.button(c, rect(left, by, pw, 32.0), label, false, id);
                        }
                    }
                }
            }
        }
    }

    fn paint_footer(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let t = self.theme.clone();
        let s = self.s;
        let y = cx.h - FOOT_H;
        c.fill(rect(0.0, y, cx.w, FOOT_H), t.bg);
        c.hline(0.0, y, cx.w, t.sep);
        let v = plume_update::VERSION;
        let status = match &self.upd {
            Upd::Dev => fill(s.dev_build, &[("v", v)]),
            Upd::Checking => s.checking.to_string(),
            Upd::Offline => fill(s.offline, &[("v", v)]),
            Upd::UpToDate => fill(s.up_to_date, &[("v", v)]),
            _ => format!("Plume Suite {v}"),
        };
        let sw = c.text_width(&status, Font::Small);
        c.text(&status, rect(24.0, y, sw + 4.0, 44.0), Font::Small, t.t3, Align::Left);
        let mut taken = 24.0 + sw + 16.0;
        if matches!(self.upd, Upd::UpToDate | Upd::Offline) {
            let lw = c.text_width(s.check_now, Font::SmallBold) + 4.0;
            let r = rect(24.0 + sw + 14.0, y + 12.0, lw, 20.0);
            c.text(s.check_now, r, Font::SmallBold, if self.hover == Some(Id::Check) { t.t1 } else { t.accent }, Align::Left);
            self.hits.add(r, Id::Check);
            taken = r.right() + 16.0;
        }
        // from the right; the number says which link gives way first when room is missing (a narrow window, a long
        // sentence on the left): the website, then the notes, then what's new. The language is the last to go: it
        // is chosen nowhere else in this window.
        let links = [(s.whats_new, Id::WhatsNew, 2), (s.notes, Id::Notes, 1), (s.website, Id::Site, 0), (plume_ui::lang::current().name(), Id::Language, 3)];
        let widths = links.map(|l| c.text_width(l.0, Font::Small) + 4.0);
        let mut keep = [true; 4];
        for giving in 0..4 {
            let n = keep.iter().filter(|k| **k).count();
            let need: f32 = widths.iter().zip(keep).filter(|(_, k)| *k).map(|(w, _)| *w).sum::<f32>() + 18.0 * n.saturating_sub(1) as f32;
            if need <= cx.w - 24.0 - taken {
                break;
            }
            if let Some(k) = links.iter().position(|l| l.2 == giving) {
                keep[k] = false;
            }
        }
        let mut x = cx.w - 24.0;
        for (k, (label, id, _)) in links.into_iter().enumerate() {
            if !keep[k] {
                continue;
            }
            let lw = widths[k];
            x -= lw;
            let r = rect(x, y + 12.0, lw, 20.0);
            c.text(label, r, Font::Small, if self.hover == Some(id) { t.t1 } else { t.t3 }, Align::Left);
            self.hits.add(r, id);
            x -= 18.0;
        }
    }

    /// The list of languages, above the footer on the right: Windows' language, then each language by its own name.
    fn paint_languages(&mut self, c: &mut Canvas, cx: &PaintCx) {
        if !self.lang_open {
            return;
        }
        let t = self.theme.clone();
        let all = rect(0.0, m::TITLE_H, cx.w, (cx.h - m::TITLE_H).max(0.0));
        self.hits.add(all, Id::LangDim);
        let names: Vec<&str> = std::iter::once(self.s.lang_auto).chain(plume_ui::lang::ALL.iter().map(|l| l.2)).collect();
        // (a low window: the lines get closer rather than leave it)
        let room = cx.h - FOOT_H - m::TITLE_H - 28.0;
        let line = (room / names.len() as f32).clamp(22.0, 32.0);
        let (w, h) = (220.0, line * names.len() as f32 + 12.0);
        let card = rect((cx.w - 24.0 - w).max(8.0), (cx.h - FOOT_H - 8.0 - h).max(m::TITLE_H + 4.0), w, h);
        c.fill_round(card, 14.0, t.solid);
        c.stroke_round(card, 14.0, t.ring, 1.0);
        self.hits.add(card, Id::DialogDim);
        let chosen = self.lang_choice.map_or(0, |l| l as usize + 1);
        for (i, name) in names.iter().enumerate() {
            let r = rect(card.x + 6.0, card.y + 6.0 + i as f32 * line, w - 12.0, line);
            if self.hover == Some(Id::Lang(i)) {
                c.fill_round(r, 8.0, t.fill2);
            }
            let (font, ink) = if i == chosen { (Font::BodyBold, t.accent) } else { (Font::Body, t.t1) };
            c.text(name, r.inset_xy(12.0, 0.0), font, ink, Align::Left);
            self.hits.add(r, Id::Lang(i));
        }
    }

    /// Removing an application, or what Windows will ask before "Set as default": a centred card over the dimmed
    /// window, Cancel then Remove (red) or Continue (accent) on the right.
    fn paint_confirm(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let s = self.s;
        let (text, ok_label, danger) = match (&self.asking, self.confirm, self.explain) {
            (Some(a), ..) => (a.text.clone(), a.ok.clone(), a.danger),
            (None, Some(i), _) => {
                let users: Vec<&str> = ALL[i].needed_by().iter().map(|a| a.name()).collect();
                let text = if users.is_empty() {
                    fill(s.confirm_remove, &[("app", ALL[i].name())])
                } else {
                    fill(s.confirm_remove_needed, &[("app", ALL[i].name()), ("users", &users.join(", "))])
                };
                (text, s.remove.to_string(), true)
            }
            (None, None, Some(i)) => (fill(s.default_explain, &[("app", ALL[i].name())]), s.continue_.to_string(), false),
            _ => return,
        };
        let ok_label = ok_label.as_str();
        let t = self.theme.clone();
        let dim = rect(0.0, m::TITLE_H, cx.w, (cx.h - m::TITLE_H).max(0.0));
        c.fill(dim, Color::hexa(0x000000, if t.dark { 0.5 } else { 0.28 }));
        self.hits.add(dim, Id::DialogDim);
        let (title, body) = text.split_once("\n\n").unwrap_or((text.as_str(), ""));
        let w = (cx.w - 48.0).min(if danger { 440.0 } else { 480.0 });
        let body_h = c.text_height(body, w - 48.0, Font::Body);
        let h = 24.0 + 24.0 + 8.0 + body_h + 24.0 + 36.0 + 24.0;
        let card = rect(((cx.w - w) / 2.0).round(), ((cx.h - h) * 0.42).round().max(m::TITLE_H + 16.0), w, h);
        c.fill_round(card, 20.0, t.solid);
        c.stroke_round(card, 20.0, t.ring, 1.0);
        self.hits.add(card, Id::DialogDim);
        c.text(title, rect(card.x + 24.0, card.y + 24.0, w - 48.0, 24.0), Font::Large, t.t1, Align::Left);
        c.text_block(body, rect(card.x + 24.0, card.y + 56.0, w - 48.0, body_h), Font::Body, t.t2);
        let by = card.bottom() - 24.0 - 36.0;
        let ow = c.text_width(ok_label, Font::BodyBold) + 40.0;
        let ok = rect(card.right() - 24.0 - ow, by, ow, 36.0);
        let hot = self.hover == Some(Id::DialogOk);
        let down = hot && self.pressed == Some(Id::DialogOk);
        let base = if danger { t.red } else { t.accent };
        let fill_ok = if down {
            base.mix(Color::hex(0), 0.18)
        } else if hot {
            base.mix(Color::hex(0xffffff), 0.1)
        } else {
            base
        };
        c.fill_round(ok, 18.0, fill_ok);
        c.text(ok_label, ok, Font::BodyBold, Color::hex(0xffffff), Align::Center);
        self.hits.add(ok, Id::DialogOk);
        let cw = c.text_width(s.cancel, Font::BodyBold) + 40.0;
        let cancel = rect(ok.x - 12.0 - cw, by, cw, 36.0);
        c.fill_round(cancel, 18.0, if self.hover == Some(Id::DialogCancel) { t.fill2 } else { t.fill });
        c.text(s.cancel, cancel, Font::BodyBold, t.t1, Align::Center);
        self.hits.add(cancel, Id::DialogCancel);
    }

    fn paint_toast(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let Some((text, _)) = &self.toast else { return };
        let t = &self.theme;
        let tw = (c.text_width(text, Font::Body) + 40.0).min(cx.w - 40.0);
        let r = rect((cx.w - tw) / 2.0, cx.h - 100.0, tw, 38.0);
        c.fill_round(r, 19.0, t.solid2);
        c.stroke_round(r, 19.0, t.ring, 1.0);
        c.text(text, r.inset_xy(16.0, 0.0), Font::Body, t.t1, Align::Center);
    }
}

impl Handler for Hub {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        let t = self.theme.clone();
        self.hits.clear();
        c.clear(t.bg);
        if self.welcome.is_some() {
            self.paint_welcome(c, cx);
            self.paint_head(c, cx);
            self.paint_toast(c, cx);
            return;
        }
        if self.screen.is_some() {
            self.video_poll();
            self.paint_screen(c, cx);
            self.paint_head(c, cx);
            self.paint_toast(c, cx);
            // a video playing: drawn again at the screen's pace (its frames)
            if self.video_animating() {
                cx.animate = true;
            }
            return;
        }
        if self.tab != Tab::Apps {
            self.paint_tab(c, cx);
            self.paint_footer(c, cx);
            self.paint_languages(c, cx);
            self.paint_head(c, cx);
            self.paint_toast(c, cx);
            self.paint_confirm(c, cx);
            self.paint_report(c, cx);
            if self.report.is_some() {
                self.paint_toast(c, cx);
            }
            return;
        }
        // la liste défile entre la barre de titre et le pied
        self.view = rect(0.0, m::TITLE_H, cx.w, (cx.h - m::TITLE_H - FOOT_H).max(0.0));
        self.clamp_scroll();
        let top = m::TITLE_H - self.scroll;
        let cw = (cx.w - 64.0).clamp(300.0, 1100.0);
        let x = (cx.w - cw) / 2.0;
        c.clip(self.view);
        let mut y = top + 30.0;
        c.text(self.s.welcome, rect(x, y, cw, 34.0), Font::Hero, t.t1, Align::Left);
        y += 40.0;
        let sub = if self.installed.iter().any(|&b| b) { self.s.sub_some } else { self.s.sub_none };
        c.text(sub, rect(x, y, cw, 20.0), Font::Body, t.t3, Align::Left);
        y += 40.0;
        y += self.paint_update(c, x, y, cw);
        y += self.paint_stale(c, x, y, cw);
        // deux colonnes dès que chaque carte garde une largeur confortable
        let cols = if cw >= 760.0 { 2 } else { 1 };
        let card_w = (cw - GAP * (cols - 1) as f32) / cols as f32;
        for (n, i) in apps::SHOWN.into_iter().enumerate() {
            let (col, row) = (n % cols, n / cols);
            let card = rect(x + col as f32 * (card_w + GAP), y + row as f32 * (CARD_H + GAP), card_w, CARD_H);
            self.cards[i] = (card.y - top, card.bottom() - top);
            if card.bottom() >= self.view.y && card.y <= self.view.bottom() {
                self.paint_app(c, i, card);
            }
        }
        let rows = COUNT.div_ceil(cols);
        y += rows as f32 * (CARD_H + GAP);
        // au bout de la liste, l'interrupteur du démarrage de Windows
        if self.can_startup {
            let row = rect(x, y, cw, 56.0);
            c.fill_round(row, 18.0, t.card);
            c.stroke_round(row, 18.0, t.sep, 1.0);
            self.switch(c, x + 20.0, y + 16.0, self.s.news_startup, Font::Body, cw - 86.0);
            y += 56.0 + GAP;
        }
        y += 16.0;
        c.unclip();
        self.content_h = y - top;
        self.paint_scrollbar(c, cx);
        self.paint_footer(c, cx);
        self.paint_languages(c, cx);
        self.paint_menu(c, cx);
        self.paint_head(c, cx);
        self.paint_toast(c, cx);
        self.paint_confirm(c, cx);
        self.paint_report(c, cx);
        if self.report.is_some() {
            self.paint_toast(c, cx);
        }
    }

    fn event(&mut self, ev: Event, cx: &mut Cx) {
        if self.screen.is_some() && self.screen_event(&ev, cx) {
            return;
        }
        // the welcome screen: Enter and Esc both mean "Get started"
        if self.welcome.is_some()
            && let Event::Key { vk: 0x0D | 0x1B, .. } = ev
        {
            self.welcome_done(cx);
            return;
        }
        // the report dialog: Esc closes it (also from its text field), the wheel scrolls its text, other keys do
        // nothing; the field's text is kept as it changes (no key sends anything)
        if self.report.is_some() {
            match ev {
                Event::Key { vk: 0x1B, .. } | Event::EditKey { vk: 0x1B, .. } => {
                    self.close_report(cx);
                    return;
                }
                Event::Key { .. } | Event::EditKey { .. } | Event::EditBlur => return,
                Event::EditChanged(words) => {
                    self.report_words(words, cx);
                    return;
                }
                Event::Wheel { dy, .. } => {
                    self.report_wheel(dy);
                    cx.repaint();
                    return;
                }
                _ => {}
            }
        }
        // the page that shows sees every event first (not under a dialog or the list of languages)
        if self.asking.is_none()
            && self.confirm.is_none()
            && self.explain.is_none()
            && !self.lang_open
            && self.report.is_none()
            && let Some(k) = self.page_now()
            && self.with_page(k, cx, |page, hub, cx| page.event(&ev, hub, cx)) == Some(true)
        {
            return;
        }
        let dialog = self.confirm.is_some() || self.explain.is_some() || self.asking.is_some();
        match ev {
            Event::MouseMove { p, .. } => {
                let h = self.hits.at(p).copied();
                if h != self.hover {
                    self.hover = h;
                    cx.repaint();
                }
            }
            Event::MouseLeave => {
                self.hover = None;
                cx.repaint();
            }
            Event::MouseDown { p, button: Button::Left, .. } => {
                self.pressed = self.hits.at(p).copied();
                cx.capture(true);
                cx.repaint();
            }
            Event::MouseUp { p, button: Button::Left, .. } => {
                cx.capture(false);
                let up = self.hits.at(p).copied();
                if let (Some(a), Some(b)) = (self.pressed.take(), up)
                    && a == b
                {
                    self.act(a, cx);
                }
                cx.repaint();
            }
            Event::Key { vk: 0x1B, .. } if self.lang_open => {
                self.lang_open = false;
                cx.repaint();
            }
            Event::Key { vk: 0x1B, .. } if self.menu.is_some() && !dialog => {
                self.menu = None;
                cx.repaint();
            }
            Event::Key { vk: 0x1B, .. } if dialog => {
                self.confirm = None;
                self.explain = None;
                self.asking = None;
                cx.repaint();
            }
            Event::Wheel { .. } | Event::Key { .. } if dialog => {}
            Event::Wheel { dy, .. } => {
                // the card menu would stay behind its button
                self.menu = None;
                self.scroll -= dy * 72.0;
                self.clamp_scroll();
                // ce qui est sous la souris a changé
                self.hover = None;
                cx.repaint();
            }
            // Page précédente / suivante, Début / Fin
            Event::Key { vk: vk @ 0x21..=0x24, .. } => {
                let page = (self.view.h - 60.0).max(60.0);
                self.scroll = match vk {
                    0x21 => self.scroll - page,
                    0x22 => self.scroll + page,
                    0x24 => 0.0,
                    _ => self.content_h,
                };
                self.clamp_scroll();
                cx.repaint();
            }
            Event::Key { vk: 0x74, .. } => {
                // F5 : vérifier de nouveau
                self.refresh();
                self.check();
                cx.repaint();
            }
            Event::Active(true) => {
                self.refresh();
                self.stale_check();
                if let Some(k) = self.page_now() {
                    self.with_page(k, cx, |page, hub, cx| page.shown(hub, cx));
                }
                cx.repaint();
            }
            Event::Opened(text) => {
                self.win.bring_to_front();
                // la personne l'ouvre elle-même : sa fenêtre ne se fermera plus toute seule
                self.from_startup = false;
                if text.contains("--update-now") {
                    self.update_requested();
                }
                cx.repaint();
            }
            Event::Timer(crate::report::SEND_TIMER) => self.report_tick(cx),
            Event::Timer(TOAST_TIMER) => {
                if self.toast.as_ref().is_none_or(|(_, at)| at.elapsed() > Duration::from_secs(5)) {
                    self.toast = None;
                    cx.timer(TOAST_TIMER, None);
                    cx.repaint();
                }
            }
            // fermer sans répondre la fenêtre ouverte au démarrage : demain
            Event::Close if self.from_startup && self.screen_is_new() && matches!(self.upd, Upd::Available(_) | Upd::Failed(_)) => self.postpone(),
            Event::Resized | Event::Scale | Event::Active(false) => cx.repaint(),
            // Windows changed its theme or its accent colour: the hub follows when it is chosen to (Appearance)
            Event::SystemTheme => crate::pages::look::apply(self, cx),
            _ => {}
        }
    }

    fn area(&self, p: Pt) -> Area {
        match self.hits.at(p) {
            Some(Id::Max) => Area::MaxButton,
            Some(Id::Min | Id::Close | Id::Tab(_)) => Area::Control,
            _ if p.y < m::TITLE_H => Area::Caption,
            _ => Area::Client,
        }
    }

    fn cursor(&self, p: Pt) -> Cursor {
        match self.hits.at(p) {
            Some(Id::Min | Id::Max | Id::Close | Id::DialogDim | Id::Slide | Id::VideoStage) | None => Cursor::Arrow,
            Some(_) => Cursor::Hand,
        }
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::run_update;
    use plume_update::{Release, VERSION};
    use std::{cell::RefCell, path::PathBuf};

    fn release(tag: &str) -> Release {
        Release { tag: tag.into(), page: String::new(), asset: None }
    }

    /// The steps an update went through.
    fn steps(offered: &str, api: &str, install_ok: bool) -> (Result<(), String>, Vec<String>) {
        let log = RefCell::new(Vec::new());
        let r = run_update(
            offered,
            || Ok(release(api)),
            |rel| {
                log.borrow_mut().push(format!("download {}", rel.tag));
                Ok(PathBuf::from("PlumeSetup.exe"))
            },
            |_| {
                log.borrow_mut().push("install".into());
                if install_ok { Ok(()) } else { Err("the installer failed (code 2)".into()) }
            },
            Some(b"the installer of this version".to_vec()),
            |bytes, tag| log.borrow_mut().push(format!("keep {} as before {tag}", String::from_utf8_lossy(bytes))),
        );
        (r, log.into_inner())
    }

    /// A version after this one: "v9.9.9", and one after it.
    const NEXT: &str = "v9.9.9";

    #[test]
    fn an_update_only_goes_to_the_version_offered_and_never_down() {
        // the API still names this version (minutes after a release), or an older one, or another one: nothing runs
        let this = format!("v{VERSION}");
        for api in [this.as_str(), "v1.0.0", "v9.9.8", "v10.0.0"] {
            let (r, log) = steps(NEXT, api, true);
            assert!(r.as_ref().is_err_and(|e| e.contains("9.9.9") && e.contains("few minutes")), "{api}: {r:?}");
            assert!(log.is_empty(), "{api}: {log:?}");
        }
        // an offer that is not newer is not installed either
        let (r, log) = steps(&this, &this, true);
        assert!(r.is_err() && log.is_empty());
        // the version offered, newer: downloaded, installed, then the installer before it is kept
        let (r, log) = steps(NEXT, NEXT, true);
        assert_eq!(r, Ok(()));
        assert_eq!(log, [format!("download {NEXT}"), "install".into(), format!("keep the installer of this version as before {NEXT}")]);
    }

    #[test]
    fn the_installer_of_the_version_before_is_kept_only_once_the_update_worked() {
        let (r, log) = steps(NEXT, NEXT, false);
        assert_eq!(r, Err("the installer failed (code 2)".into()));
        assert_eq!(log, [format!("download {NEXT}"), "install".to_string()], "the kept installer was replaced although the update failed");
    }
}
