//! Plume Suite's window: its state, its events, and the long work (installer, downloads), which runs on other threads
//! while the window stays alive. What is drawn is elsewhere: the frame (sidebar, dialogs, messages) in frame.rs, the
//! Apps page in list.rs, the pages in pages/, the what's new screen, which takes the whole window, in screen.rs.

use crate::{
    apps::{self, ALL, App, COUNT},
    i18n::{Strings, fill},
    news::News,
    pages::{self, Page, tr},
    screen::Screen,
    startup,
    tools::Fetch,
};
use plume_ui::{
    Area, Button, Canvas, Cursor, Cx, Event, Font, Gfx, Handler, Hits, PaintCx, Pt, Rect, Theme, Window,
    parts::{self, PAGE_PAD, TITLE_H},
    pt, rect,
};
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
    include_bytes!("../../../assets/brand/plume-snap-256.png"),
    include_bytes!("../../../assets/brand/plume-replay-256.png"),
    include_bytes!("../../../assets/brand/plume-suite-256.png"),
];
/// Le logo de Plume Suite (dans la barre de titre).
pub const SUITE_LOGO: usize = COUNT;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Id {
    /// The sidebar: Apps, Today (2: Settings, on its last page), the pages of Settings; and a place of the page that
    /// shows (the page's own number for it).
    Tab(usize),
    Sub(usize),
    Page(u16),
    /// The language: its link at the foot of the sidebar, a line of its list (0: Windows' language, then `plume_ui::lang::ALL`),
    /// and the rest of the window while the list is open.
    Language,
    Lang(usize),
    LangDim,
    Min,
    Max,
    Close,
    /// The scroll bar; the foot of the narrow sidebar (its menu).
    Scroll,
    Foot,
    /// The search field of the Apps page and its cross.
    Find,
    FindClear,
    /// Install an app, or (it waits for its turn) no longer; then all of them.
    Install(usize),
    InstallAll,
    /// The heading of the apps that get no more updates: opens or closes their section.
    Retired,
    /// "Try again" / "Download": the tools an installed app needs (tools.rs).
    Tools(usize),
    Open(usize),
    Remove(usize),
    /// "Set as default": the app registers its file types, then Windows' Default apps page opens.
    SetDefault(usize),
    /// The three dots of an installed app's tile, a line of its menu (Set as default, Update and Remove keep their own
    /// names there), and the rest of the window while it is open (card_menu.rs).
    More(usize),
    MenuLine(usize),
    MenuDim,
    Update,
    /// Update every app the kept installer has a newer version of (no download).
    UpdateKept,
    /// The result of the last update (outcome.rs): the kept installer writes what is left, or the line goes.
    Finish,
    OutcomeClose,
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
    /// The Update of an app's card: that app alone (versions.rs).
    AppUpdate(usize),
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
    pub gfx: Rc<Gfx>,
    pub theme: Theme,
    pub s: &'static Strings,
    pub hits: Hits<Id>,
    pub hover: Option<Id>,
    pub pressed: Option<Id>,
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
    pub cards: [(f32, f32); COUNT],
    /// What is drawn now is inside the scrolled part: only what shows of it can be pressed.
    pub scrolled: bool,
    /// The scroll bar is held.
    pub drag_scroll: Option<()>,
    /// The search of the Apps page (list.rs): what is typed, whether the field has (or will have) the keyboard, whether
    /// Windows' field is there, and where it goes.
    pub query: String,
    pub finding: bool,
    pub find_shown: bool,
    pub find_rect: Option<Rect>,
    /// The apps to install once the one under way is over, in order; and those installed since the page showed: they
    /// stay where Install was pressed.
    pub queue: Vec<usize>,
    pub fresh: [bool; COUNT],
    /// The section of the apps that get no more updates is open (closed at each start).
    pub retired_open: bool,
    /// The apps to update from the kept installer once the one under way is over.
    pub updates: Vec<usize>,
    /// The next image is wanted at once (see `paint`).
    pub again: bool,
    /// The application whose removal is being confirmed (dialog open).
    pub confirm: Option<usize>,
    /// The list of languages is open; and the language chosen here (None: Windows' language).
    pub lang_open: bool,
    pub lang_at: Pt,
    /// The menu of the narrow sidebar's foot is open.
    pub foot_open: bool,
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
    /// Opened by a right click: there rather than under the button.
    pub menu_at: Option<Pt>,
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
    /// The tools (FFmpeg, yt-dlp) of each app installed here, while they are fetched or when they could not be
    /// (tools.rs).
    pub fetches: [Option<Fetch>; COUNT],
    /// Each app's own version: installed, in the kept installer, in the latest release (versions.rs).
    pub versions: crate::versions::State,
    /// What the last installation did (outcome.rs), and the kept installer finishing it now.
    pub outcome: Option<crate::outcome::Outcome>,
    pub finishing: bool,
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

/// A logo of [`LOGOS`], ready for Direct2D.
pub fn png(wic: &IWICImagingFactory, k: usize) -> Option<IWICBitmapSource> {
    let bytes = LOGOS[k];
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
pub fn run_update(
    offered: &str,
    latest: impl FnOnce() -> Result<plume_update::Release, String>,
    download: impl FnOnce(&plume_update::Release) -> Result<std::path::PathBuf, String>,
    install: impl FnOnce(&std::path::Path) -> Result<(), String>,
    before: Option<Vec<u8>>,
    keep: impl FnOnce(&[u8], &str),
) -> Result<(), String> {
    let rel = latest()?;
    let same = !plume_update::newer(&rel.tag, offered) && !plume_update::newer(offered, &rel.tag);
    if !same || !plume_update::newer(&rel.tag, plume_update::SUITE_VERSION) {
        return Err(fill(tr("version {v} is not ready to download yet. Try again in a few minutes"), &[("v", offered.trim_start_matches('v'))]));
    }
    let file = download(&rel)?;
    // closing the window no longer cuts what follows
    let _hold = apps::must_finish().ok_or("closing")?;
    install(&file)?;
    // (Settings › Repair › Go back)
    if let Some(bytes) = before {
        keep(&bytes, &rel.tag);
    }
    Ok(())
}

/// The language chosen in the settings (None: Windows').
fn lang_choice() -> Option<plume_ui::lang::Lang> {
    plume_ui::lang::chosen_in(&std::fs::read_to_string(crate::apps::data_dir().join("settings.json")).ok()?)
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
            scrolled: false,
            drag_scroll: None,
            query: String::new(),
            finding: false,
            find_shown: false,
            find_rect: None,
            queue: Vec::new(),
            fresh: [false; COUNT],
            retired_open: false,
            updates: Vec::new(),
            again: false,
            confirm: None,
            lang_open: false,
            lang_at: pt(0.0, 0.0),
            foot_open: false,
            lang_choice: lang_choice(),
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
            // (a start added or removed elsewhere meanwhile counts)
            startup_on: startup::sync(),
            can_startup: startup::can_register(),
            tab: Tab::Apps,
            sub: 0,
            pages: pages::all(),
            scrolls: [0.0; 3],
            asking: None,
            menu: None,
            menu_anchor: rect(0.0, 0.0, 0.0, 0.0),
            menu_at: None,
            menu_lines_now: Vec::new(),
            opened: None,
            welcome: None,
            report: None,
            report_log: Vec::new(),
            stale: Default::default(),
            fetches: Default::default(),
            versions: Default::default(),
            outcome: None,
            finishing: false,
        };
        h.refresh();
        h.outcome_open();
        // tools fetched after an install, not finished last time (the window was closed meanwhile)
        h.resume_tools();
        // the apps an update left on their old program (also right after an update: `--updated`)
        h.stale_check();
        // the first launch on this PC: the welcome screen first (never at Windows start-up, after an update, or when
        // another app asks for the update)
        if start.found.is_none()
            && !start.updated
            && !start.update_now
            && crate::welcome::allowed()
            && crate::welcome::first_launch(&traces, plume_update::SUITE_VERSION)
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
        self.versions_refresh();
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

    /// Scrolls the page until the app `i` shows (at the top when the card up there speaks of it).
    #[cfg_attr(not(feature = "test-hook"), allow(dead_code))]
    pub fn reveal(&mut self, i: usize) {
        // (its section is closed: its heading comes into view, and the app at the next call)
        self.retired_open |= ALL[i].retired();
        if self.fetches[i].is_some() && !self.fresh[i] {
            self.scroll = 0.0;
            return;
        }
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

    /// The scroll bar held at the height `y`.
    fn scroll_to(&mut self, y: f32, cx: &mut Cx) {
        let part = ((y - self.view.y) / self.view.h.max(1.0)).clamp(0.0, 1.0);
        self.scroll = part * (self.content_h - self.view.h).max(0.0);
        self.clamp_scroll();
        cx.repaint();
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
            // what a newer release brings to each app (its apps.json; None: it has none)
            let release =
                found.as_ref().ok().filter(|t| plume_update::newer(t, plume_update::SUITE_VERSION)).map(|t| (t.clone(), crate::versions::fetch_release(t)));
            sender.send(move |h, cx| {
                if let Some(hub) = h.as_any().downcast_mut::<Hub>() {
                    hub.versions.release = release;
                    hub.upd = match found {
                        Ok(tag) if plume_update::newer(&tag, plume_update::SUITE_VERSION) => Upd::Available(tag),
                        Ok(_) => Upd::UpToDate,
                        Err(_) => Upd::Offline,
                    };
                    if let Upd::Available(tag) = hub.upd.clone() {
                        hub.offer(&tag);
                    }
                    // (asked once: nothing found now is not an answer for an update found another day)
                    if std::mem::take(&mut hub.update_when_found) && matches!(hub.upd, Upd::Available(_)) {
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
        self.update_apps(Vec::new())
    }

    /// The update to the version found, for Plume Suite and the apps `keys` (none: every installed app).
    pub fn update_apps(&mut self, keys: Vec<&'static str>) {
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
                    crate::outcome::after(|| plume_update::install_apps(file, &keys))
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
                        // (the line above says it: not twice)
                        hub.outcome = None;
                        hub.versions.updating = None;
                        cx.repaint();
                    }
                }),
            };
        });
    }

    /// Relance la nouvelle version une fois cette fenêtre fermée (`apps::relaunch`, à la fin de `main`).
    pub fn restart(&mut self, cx: &mut Cx) {
        self.reopen(&["--updated"], cx);
    }

    /// Closes this window and opens Plume Suite again: in its place, or behind what the person went on to do meanwhile.
    pub fn reopen(&mut self, args: &[&'static str], cx: &mut Cx) {
        apps::relaunch_after_close(args, startup::in_front(self.win.hwnd));
        cx.after(|w| w.close());
    }

    /// The window speaks this language (None: Windows') from its next image on.
    fn speak(&mut self, choice: Option<plume_ui::lang::Lang>) {
        plume_ui::lang::choose(choice.map_or("system", |l| l.code()));
        self.lang_choice = choice;
        self.s = crate::i18n::strings(matches!(plume_ui::lang::current(), plume_ui::lang::Lang::Fr));
    }

    /// The settings file was replaced (a restore, its undo): the window takes its language and its look, as the other apps
    /// do when they open.
    pub fn take_settings(&mut self, cx: &mut Cx) {
        self.speak(lang_choice());
        pages::look::apply(self, cx);
    }

    // ───────────────────────── applications ─────────────────────────

    pub fn run(&mut self, i: usize, install: bool, cx: &mut Cx) {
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
            // a removal goes on without this window, and may be waiting for an answer: closing the window does not wait for it
            let _hold = match install.then(apps::must_finish) {
                Some(None) => return,
                held => held,
            };
            // (3: installed, without its shortcut or its entry in Windows' settings)
            let r = apps::run_setup(&[if install { "--install" } else { "--uninstall" }, key])
                .map(|c| if install && c == plume_update::EXIT_REGISTRATION { 0 } else { c });
            drop(turn);
            sender.send(move |h, cx| {
                if let Some(hub) = h.as_any().downcast_mut::<Hub>() {
                    hub.busy = None;
                    hub.refresh();
                    // the tools it needs (FFmpeg, yt-dlp) come right after, while it can already be opened; a removed
                    // app's card forgets them (the tools folder stays: other apps share it)
                    if matches!(r, Ok(0)) {
                        if install {
                            hub.fresh[i] = hub.tab == Tab::Apps;
                            hub.fetch_tools(i, false, cx);
                        } else if !hub.installed[i] {
                            hub.fresh[i] = false;
                            hub.fetches[i] = None;
                            crate::tools::set_pending(ALL[i], false);
                        }
                    }
                    let s = hub.s;
                    let ok = matches!(r, Ok(0));
                    match r {
                        // Plume FEx ouvre maintenant les dossiers : on le dit, avec le moyen de revenir en arrière
                        Ok(0) if install && ALL[i] == apps::App::Fex => hub.say(s.fex_default.to_string(), cx),
                        Ok(0) => {}
                        // 1 : l'utilisateur a renoncé (désinstallation de Plume Web)
                        Ok(1) if !install => {}
                        // 4 : l'appli est encore ouverte ; 6 : Plume Notepad remplace encore le Bloc-notes ; 8 : les
                        // réglages de Plume Boost ne sont pas annulés. L'installeur vient de le dire dans son propre
                        // message : pas de second « erreur 4 » ici
                        Ok(4 | 6 | 8) if !install => {}
                        Ok(code) => hub.say(fill(s.failed, &[("e", &code.to_string())]), cx),
                        Err(e) if e == "missing-setup" => hub.say(s.missing_setup.to_string(), cx),
                        Err(e) => hub.say(fill(s.failed, &[("e", &e)]), cx),
                    }
                    if install {
                        hub.next_install(ok, cx);
                    }
                    cx.repaint();
                }
            });
        });
    }

    /// The percent of another card's download of the same tool, while this card waits for it (Music then Cut).
    pub fn borrowed_percent(&self, i: usize) -> Option<u32> {
        let Some(Fetch::Getting { tool, percent: None, .. }) = &self.fetches[i] else { return None };
        self.fetches.iter().enumerate().find_map(|(k, f)| match f {
            Some(Fetch::Getting { tool: t, percent: Some(p), waiting: false }) if k != i && t == tool => Some(*p),
            _ => None,
        })
    }

    /// The tools (FFmpeg, yt-dlp) the app needs, fetched by its own `--install-tools` on another thread: first what
    /// is missing, then (not on a metered connection unless `clicked`) the download, shown on its card.
    pub fn fetch_tools(&mut self, i: usize, clicked: bool, cx: &mut Cx) {
        let app = ALL[i];
        if !crate::tools::has_tools(app) || !app.installed() || self.fetches[i].as_ref().is_some_and(|f| f.running()) {
            return;
        }
        self.fetches[i] = Some(Fetch::Checking);
        crate::tools::set_pending(app, true);
        cx.repaint();
        let sender = self.win.sender();
        let show = move |f: Option<Fetch>, done: Option<bool>| {
            sender.send(move |h, cx| {
                if let Some(hub) = h.as_any().downcast_mut::<Hub>() {
                    hub.fetches[i] = f;
                    match done {
                        Some(true) => {
                            crate::tools::set_pending(app, false);
                            hub.say(fill(tr("{app} is ready: everything it needs is installed."), &[("app", app.name())]), cx);
                        }
                        Some(false) => crate::tools::set_pending(app, false),
                        None => {}
                    }
                    cx.repaint();
                }
            });
        };
        std::thread::spawn(move || {
            use crate::tools::why_of;
            use plume_update::tools::Line;
            let missing = match crate::tools::missing(app) {
                // everything is there already (another app fetched it): nothing to say; or the app cannot tell (its
                // command did not answer): it fetches its tools itself when it needs them, as before
                Ok(m) if m.is_empty() => return show(None, Some(false)),
                Ok(m) => m,
                Err(_) => return show(None, Some(false)),
            };
            let names: Vec<String> = missing.iter().map(|(t, _)| t.clone()).collect();
            // (the question is asked to Windows through COM, on this thread)
            startup::use_com();
            if !clicked && startup::metered() {
                let mb = missing.iter().map(|(_, mb)| mb).sum();
                return show(Some(Fetch::Metered { tools: names, mb }), None);
            }
            show(Some(Fetch::Getting { tool: names[0].clone(), percent: None, waiting: false }), None);
            let mut failed: Vec<String> = Vec::new();
            let code = crate::tools::fetch(app, &mut |line| match line {
                Line::Get { tool, percent } => show(Some(Fetch::Getting { tool, percent: Some(percent), waiting: false }), None),
                Line::Wait(tool) => show(Some(Fetch::Getting { tool, percent: None, waiting: true }), None),
                Line::Fail { tool, .. } => failed.push(tool),
                _ => {}
            });
            if code == plume_update::tools::EXIT_DONE {
                show(None, Some(true));
            } else {
                let tools = if failed.is_empty() { names } else { failed };
                show(Some(Fetch::Failed { tools, why: why_of(code) }), None);
            }
        });
    }

    /// At the opening of the window: the apps whose tools were asked for here and did not all come (the window was
    /// closed during the download). Their card says so, with "Try again".
    fn resume_tools(&mut self) {
        for app in crate::tools::pending() {
            let i = app as usize;
            if !app.installed() {
                crate::tools::set_pending(app, false);
                continue;
            }
            self.fetches[i] = Some(Fetch::Checking);
            let sender = self.win.sender();
            std::thread::spawn(move || {
                let r = crate::tools::missing(app);
                sender.send(move |h, cx| {
                    if let Some(hub) = h.as_any().downcast_mut::<Hub>()
                        && hub.fetches[i] == Some(Fetch::Checking)
                    {
                        hub.fetches[i] = match r {
                            Ok(m) if !m.is_empty() => {
                                Some(Fetch::Failed { tools: m.into_iter().map(|(t, _)| t).collect(), why: crate::tools::Why::Unfinished })
                            }
                            _ => {
                                crate::tools::set_pending(app, false);
                                None
                            }
                        };
                        cx.repaint();
                    }
                });
            });
        }
    }

    /// Something is over the page: a menu, a dialog. The page's own keys and its text field wait.
    pub fn covered(&self) -> bool {
        self.dialog() || self.report.is_some() || self.menu.is_some() || self.lang_open || self.foot_open
    }

    fn dialog(&self) -> bool {
        self.confirm.is_some() || self.explain.is_some() || self.asking.is_some()
    }

    pub fn act(&mut self, id: Id, cx: &mut Cx) {
        if self.foot_open && id != Id::Foot {
            self.foot_open = false;
        }
        // a line of an app's menu closes it
        if matches!(id, Id::SetDefault(_) | Id::Remove(_) | Id::AppUpdate(_)) {
            self.menu = None;
        }
        match id {
            Id::Scroll => {}
            Id::Foot => self.foot_open = !self.foot_open,
            Id::Find => self.find_start(None),
            Id::FindClear => {
                self.find_clear();
                self.win.edit_set_text("");
            }
            Id::Min => cx.after(|w| w.minimize()),
            Id::Max => cx.after(|w| w.toggle_maximize()),
            Id::Close => cx.after(|w| w.close()),
            Id::Install(i) => self.ask_install(i, cx),
            Id::InstallAll => self.install_all(cx),
            Id::Retired => self.retired_open = !self.retired_open,
            Id::UpdateKept => self.update_kept(cx),
            Id::Finish => self.outcome_finish(cx),
            Id::OutcomeClose => self.outcome_close(),
            Id::Tools(i) => self.fetch_tools(i, true, cx),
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
            Id::More(i) => {
                self.toggle_menu(i);
                self.menu_at = None;
            }
            Id::MenuLine(k) => self.menu_act(k, cx),
            Id::MenuDim => self.menu = None,
            Id::Tab(i) => self.show_tab([Tab::Apps, Tab::Today, Tab::Settings][i.min(2)], self.sub, cx),
            Id::Sub(i) => self.show_tab(Tab::Settings, i, cx),
            Id::GetStarted => self.welcome_done(cx),
            Id::ReportSend | Id::ReportProblem | Id::ReportIdea | Id::ReportCopy | Id::ReportSave | Id::ReportDiscord | Id::ReportClose => {
                self.report_act(id, cx)
            }
            Id::Stale => self.stale_restart(cx),
            Id::AppUpdate(i) => self.update_app(i, cx),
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
            Id::Language => {
                // the list opens above the link of the sidebar, or beside the menu of the narrow one
                let r = self.hits.rect_of(|id| *id == Id::Language).unwrap_or_default();
                self.lang_at = pt(r.x - 10.0, r.y - 6.0);
                self.lang_open = !self.lang_open;
            }
            Id::LangDim => self.lang_open = false,
            Id::Lang(i) => {
                // kept for every Plume app (they read it when they open), and this window speaks it at once
                let choice = i.checked_sub(1).and_then(|k| plume_ui::lang::ALL.get(k)).map(|l| l.0);
                pages::set_setting("lang", choice.map_or("system", |l| l.code()).into());
                self.speak(choice);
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
        self.foot_open = false;
        self.menu = None;
        self.hover = None;
        // the apps installed since take their place among the others; the search is over
        self.fresh = [false; COUNT];
        if tab != Tab::Apps {
            self.query.clear();
            self.finding = false;
        }
        if let Some(k) = self.page_now() {
            self.with_page(k, cx, |page, hub, cx| page.shown(hub, cx));
        }
        cx.repaint();
    }

    /// A clickable place of the page that shows (only the part of the page that is in view).
    pub fn page_hit(&mut self, r: Rect, n: u16) {
        let r = r.intersect(&self.view);
        if !r.is_empty() {
            self.hits.add(r, Id::Page(n));
        }
    }

    /// How the place `n` of the page is now, for the kit.
    pub fn page_st(&self, n: u16) -> parts::St {
        self.st(&Id::Page(n))
    }

    /// A button of the page (`n` None: shown, not clickable).
    pub fn page_button(&mut self, c: &mut Canvas, r: Rect, label: &str, primary: bool, n: Option<u16>) {
        self.button(c, r, label, primary, n.map(Id::Page));
    }

    /// A few choices side by side in `r`, at the places `ns` of the page.
    pub fn page_choices(&mut self, c: &mut Canvas, r: Rect, labels: &[&str], chosen: usize, ns: &[u16]) {
        let ids: Vec<Id> = ns.iter().map(|n| Id::Page(*n)).collect();
        let hot = ids.iter().position(|id| self.hover == Some(*id));
        for (q, n) in c.choices(r, labels, chosen, hot, &ids).into_iter().zip(ns) {
            self.page_hit(q, *n);
        }
    }

    /// A switch alone, in the middle of `r`; `name`: what it switches.
    pub fn page_switch(&mut self, c: &mut Canvas, r: Rect, name: &str, on: bool, n: u16) {
        c.toggle(r, name, self.page_st(n).on(on), &Id::Page(n));
        self.page_hit(r, n);
    }

    /// A switch and its text, clickable as the place `n` of the page. Returns the width taken (height: 24).
    pub fn toggle(&mut self, c: &mut Canvas, x: f32, y: f32, label: &str, on: bool, n: u16) -> f32 {
        let t = self.theme.clone();
        let lw = c.text_width(label, Font::Body).ceil();
        c.toggle(rect(x, y, parts::TOGGLE_W, 24.0), label, self.page_st(n).on(on), &Id::Page(n));
        c.secret(|c| c.text(label, rect(x + 52.0, y, lw + 4.0, 24.0), Font::Body, t.t1, plume_ui::Align::Left));
        self.page_hit(rect(x, y, 52.0 + lw, 24.0), n);
        52.0 + lw
    }

    /// Opens a dialog over the window: `text` is a title, an empty line, then the explanation; OK (red when
    /// `danger`) clicks the place `n` of the page, Cancel and Esc close it.
    pub fn ask(&mut self, text: String, ok: &str, danger: bool, n: u16) {
        self.asking = Some(Ask { text, ok: ok.to_string(), danger, n });
    }

    /// Today or a page of Settings: its title and the line that explains it, then the page itself, which scrolls.
    fn paint_tab(&mut self, c: &mut Canvas, area: Rect) {
        let (x, cw) = (area.x + PAGE_PAD, (area.w - 2.0 * PAGE_PAD).clamp(200.0, 860.0));
        let title = match (self.tab, self.sub) {
            (Tab::Settings, 0) => tr("Appearance"),
            (Tab::Settings, 1) => tr("Startup and shortcuts"),
            (Tab::Settings, 2) => tr("Move to another PC"),
            (Tab::Settings, _) => tr("Repair"),
            _ => tr("Today"),
        };
        let k = self.page_now();
        let sub = k.and_then(|k| self.pages[k].as_ref()).map_or("", |p| p.intro());
        let top = c.page_title(x, TITLE_H, cw, title, sub);
        self.view = rect(area.x, top, area.w, (area.h - top).max(0.0));
        self.clamp_scroll();
        self.scrolled = true;
        c.clip(self.view);
        let y0 = top - self.scroll;
        let mut y = y0;
        if let Some(k) = k
            && let Some(mut page) = self.pages[k].take()
        {
            y += page.paint(self, c, x, y, cw);
            self.pages[k] = Some(page);
        }
        c.unclip();
        self.scrolled = false;
        self.content_h = y + 28.0 - y0;
        self.paint_scrollbar(c);
    }
}

impl Hub {
    fn paint_all(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        let t = self.theme.clone();
        c.skin(&t);
        self.hits.clear();
        self.scrolled = false;
        c.clear(t.bg);
        if self.screen.is_some() || self.welcome.is_some() {
            self.place_find();
        }
        if self.welcome.is_some() {
            self.paint_welcome(c, cx);
            self.paint_head(c, cx);
            self.paint_toast(c, cx);
            cx.animate |= std::mem::take(&mut self.again);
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
        let side = Hub::side_w(cx.w);
        let area = rect(side, 0.0, cx.w - side, cx.h);
        if self.tab == Tab::Apps {
            self.paint_list(c, cx, area);
        } else {
            self.paint_tab(c, area);
        }
        self.paint_side(c, cx);
        self.paint_caption(c, cx);
        self.paint_menu(c, cx);
        self.paint_foot_menu(c, cx);
        self.paint_languages(c, cx);
        self.paint_confirm(c, cx);
        self.paint_report(c, cx);
        self.paint_toast(c, cx);
        self.place_find();
        // a card drawn with the height of the image before: once more, at its right height
        if std::mem::take(&mut self.again) {
            cx.animate = true;
        }
    }
}

impl Handler for Hub {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        self.paint_all(c, cx);
        #[cfg(feature = "test-hook")]
        crate::test_hook::shoot(c);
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
        if self.screen.is_none() && self.welcome.is_none() && self.find_event(&ev, cx) {
            return;
        }
        // the page that shows sees every event first (not under a menu or a dialog)
        if !self.covered()
            && let Some(k) = self.page_now()
            && self.with_page(k, cx, |page, hub, cx| page.event(&ev, hub, cx)) == Some(true)
        {
            return;
        }
        let dialog = self.dialog();
        match ev {
            Event::MouseMove { p, .. } if self.drag_scroll.is_some() => self.scroll_to(p.y, cx),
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
                if self.pressed == Some(Id::Scroll) {
                    self.drag_scroll = Some(());
                    self.scroll_to(p.y, cx);
                }
                cx.capture(true);
                cx.repaint();
            }
            // the right button on an installed app: its menu, there
            Event::MouseUp { p, button: Button::Right, .. } => {
                if let Some(Id::Open(i) | Id::More(i) | Id::AppUpdate(i)) = self.hits.at(p).copied()
                    && self.installed[i]
                    && !self.covered()
                {
                    self.menu = None;
                    self.toggle_menu(i);
                    self.menu_at = Some(p);
                    cx.repaint();
                }
            }
            Event::MouseUp { p, button: Button::Left, .. } => {
                cx.capture(false);
                self.drag_scroll = None;
                let up = self.hits.at(p).copied();
                if let (Some(a), Some(b)) = (self.pressed.take(), up)
                    && a == b
                {
                    self.act(a, cx);
                }
                cx.repaint();
            }
            Event::Key { vk: 0x1B, .. } if self.lang_open || self.foot_open => {
                self.lang_open = false;
                self.foot_open = false;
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
                self.lang_open = false;
                self.foot_open = false;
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
                self.fresh = [false; COUNT];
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
            Some(Id::Min | Id::Close) => Area::Control,
            // (a dialog covers the title bar too: it still moves the window)
            Some(Id::DialogDim) | None if p.y < TITLE_H => Area::Caption,
            _ => Area::Client,
        }
    }

    fn cursor(&self, p: Pt) -> Cursor {
        match self.hits.at(p) {
            Some(Id::Min | Id::Max | Id::Close | Id::Scroll | Id::DialogDim | Id::MenuDim | Id::LangDim | Id::Slide | Id::VideoStage | Id::Find) | None => {
                Cursor::Arrow
            }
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
    use plume_update::{Release, SUITE_VERSION as VERSION};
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
