//! L'apparence commune aux applis Plume : le thème (clair, sombre ou comme Windows), la couleur d'accent et la
//! taille de l'interface, choisis une fois dans Plume Suite (Réglages › Apparence).
//!
//! Ordre, comme pour la langue (`lang.rs`) : le réglage de l'appli quand ce n'est pas « système » > le choix de
//! Plume Suite (`%LOCALAPPDATA%\Plume\Suite\settings.json` : `"theme"`, `"accent"`, `"scale"`) > ce que les applis
//! faisaient avant (le thème et l'accent de Plume Web, `plume.json`, et la couleur propre à chaque appli) > Windows.
//!
//! Pour les essais : `PLUME_SUITE_THEME` (light | dark), `PLUME_SUITE_ACCENT` (#rrggbb | windows | default),
//! `PLUME_SUITE_SCALE` (0.9 … 1.5) et `PLUME_SUITE_GLASS` (1 : le verre) remplacent le choix de Plume Suite.
//!
//! La taille s'applique d'elle-même à toutes les fenêtres du kit (`window::zoom`) : rien à faire dans les applis.

use super::{geom::Color, theme::Theme};
use std::{path::PathBuf, sync::Mutex};
use windows::{
    Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
    core::w,
};

/// Le thème choisi dans Plume Suite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Comme Windows (ou ce que l'appli faisait avant).
    System,
    Light,
    Dark,
}

impl Mode {
    /// « light », « dark » ; tout le reste (« system », « auto », vide…) : comme Windows.
    pub fn parse(s: &str) -> Mode {
        match s.trim().to_ascii_lowercase().as_str() {
            "light" => Mode::Light,
            "dark" => Mode::Dark,
            _ => Mode::System,
        }
    }

    /// Ce qui s'écrit dans le fichier de réglages.
    pub fn code(self) -> &'static str {
        match self {
            Mode::System => "system",
            Mode::Light => "light",
            Mode::Dark => "dark",
        }
    }
}

/// La couleur d'accent choisie dans Plume Suite.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Accent {
    /// Celle de Plume : chaque appli garde la sienne.
    Default,
    /// Celle de Windows.
    Windows,
    Color(Color),
}

impl Accent {
    /// « windows », « #rrggbb » ; tout le reste : celle de Plume.
    pub fn parse(s: &str) -> Accent {
        let s = s.trim();
        if s.eq_ignore_ascii_case("windows") {
            return Accent::Windows;
        }
        Color::parse(s).map_or(Accent::Default, Accent::Color)
    }

    /// Ce qui s'écrit dans le fichier de réglages (None : la clé est retirée).
    pub fn code(self) -> Option<String> {
        match self {
            Accent::Default => None,
            Accent::Windows => Some("windows".into()),
            Accent::Color(c) => Some(hex(c)),
        }
    }
}

/// « #rrggbb » d'une couleur.
pub fn hex(c: Color) -> String {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    format!("#{:02x}{:02x}{:02x}", b(c.r), b(c.g), b(c.b))
}

/// Les tailles de l'interface proposées (1.0 : la taille de Windows).
pub const SCALES: [f32; 5] = [0.9, 1.0, 1.1, 1.25, 1.5];

/// Les couleurs d'accent proposées et leur nom anglais : un texte blanc reste lisible dessus, et elles se voient
/// sur le fond clair comme sur le sombre (vérifié par les essais ci-dessous).
pub const SWATCHES: [(u32, &str); 10] = [
    (0x2563eb, "Blue"),
    (0x5b5fd6, "Indigo"),
    (0x9333ea, "Purple"),
    (0xd02670, "Pink"),
    (0xdc2626, "Red"),
    (0xc2410c, "Orange"),
    (0xa16207, "Amber"),
    (0x15803d, "Green"),
    (0x0f766e, "Teal"),
    (0x64748b, "Graphite"),
];

/// Ce qui est choisi dans Plume Suite.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Choice {
    pub mode: Mode,
    pub accent: Accent,
    pub scale: f32,
    /// Glass: panes of frosted glass over a soft coloured background, in every app (see `Theme::new`).
    pub glass: bool,
}

impl Default for Choice {
    fn default() -> Self {
        Choice { mode: Mode::System, accent: Accent::Default, scale: 1.0, glass: false }
    }
}

/// Une taille acceptable (de 0.9 à 1.5), sinon 1.0.
pub fn clean_scale(v: f64) -> f32 {
    if v.is_finite() && (0.899..=1.501).contains(&v) { ((v * 100.0).round() / 100.0) as f32 } else { 1.0 }
}

/// Le choix écrit dans le fichier de réglages de Plume Suite (un objet JSON). Une valeur absente ou fausse : celle
/// par défaut.
pub fn parse(cfg: &str) -> Choice {
    let v = serde_json::from_str::<serde_json::Value>(cfg.trim_start_matches('\u{feff}')).unwrap_or_default();
    Choice {
        mode: v["theme"].as_str().map_or(Mode::System, Mode::parse),
        accent: v["accent"].as_str().map_or(Accent::Default, Accent::parse),
        scale: v["scale"].as_f64().map_or(1.0, clean_scale),
        glass: v["glass"].as_bool().unwrap_or(false),
    }
}

/// Le fichier de réglages de Plume Suite.
pub fn hub_file() -> PathBuf {
    plume_dir().join("Suite").join("settings.json")
}

pub(crate) fn plume_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default().join("Plume")
}

/// Le choix de Plume Suite lu à neuf : le fichier, puis les variables d'essai par-dessus.
fn read_hub() -> Choice {
    let mut c = std::fs::read_to_string(hub_file()).map(|t| parse(&t)).unwrap_or_default();
    if let Ok(t) = std::env::var("PLUME_SUITE_THEME")
        && Mode::parse(&t) != Mode::System
    {
        c.mode = Mode::parse(&t);
    }
    if let Ok(a) = std::env::var("PLUME_SUITE_ACCENT") {
        c.accent = Accent::parse(&a);
    }
    if let Some(s) = std::env::var("PLUME_SUITE_SCALE").ok().and_then(|s| s.trim().parse::<f64>().ok()) {
        c.scale = clean_scale(s);
    }
    if let Ok(g) = std::env::var("PLUME_SUITE_GLASS") {
        c.glass = g.trim() == "1";
    }
    c
}

/// Ce que Plume Web a choisi (`cfg.theme`, `cfg.accent` de `plume.json`) : ce que la suite suivait avant.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Web {
    pub dark: Option<bool>,
    pub accent: Option<Color>,
}

/// `plume.json` de Plume Web.
pub fn parse_web(text: &str) -> Web {
    let v = serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}')).unwrap_or_default();
    let cfg = &v["cfg"];
    Web {
        dark: match cfg["theme"].as_str() {
            Some("dark") => Some(true),
            Some("light") => Some(false),
            _ => None,
        },
        accent: cfg["accent"].as_str().and_then(Color::parse),
    }
}

struct Cache {
    hub: Option<Choice>,
    web: Option<Web>,
}

static CACHE: Mutex<Cache> = Mutex::new(Cache { hub: None, web: None });

/// Le choix de Plume Suite (lu une fois).
pub fn hub() -> Choice {
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    *c.hub.get_or_insert_with(read_hub)
}

/// Le choix de Plume Web (lu une fois).
pub fn web() -> Web {
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    *c.web.get_or_insert_with(|| std::fs::read_to_string(plume_dir().join("plume.json")).map(|t| parse_web(&t)).unwrap_or_default())
}

/// Relire les fichiers au prochain appel (Plume Suite vient de changer son choix).
pub fn reload() {
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    c.hub = None;
    c.web = None;
}

/// Windows est en sombre (pour les applications).
pub fn windows_dark() -> bool {
    reg_dword(w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), w!("AppsUseLightTheme")) == Some(0)
}

/// A contrast theme of Windows is on: whether its windows are dark. (It does not touch the setting that
/// [`windows_dark`] reads.) Tests: PLUME_SUITE_CONTRAST (dark | light).
pub fn contrast_theme() -> Option<bool> {
    use windows::Win32::{
        Graphics::Gdi::{COLOR_WINDOW, GetSysColor},
        UI::{
            Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
            WindowsAndMessaging::{SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW},
        },
    };
    #[cfg(feature = "test-hook")]
    if let Ok(v) = std::env::var("PLUME_SUITE_CONTRAST") {
        return Some(v == "dark");
    }
    let mut h = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    let read = unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, h.cbSize, Some(&mut h as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    // (0x00BBGGRR)
    let ground = |v: u32| Color::hex(((v & 0xff) << 16) | (v & 0xff00) | ((v >> 16) & 0xff));
    (read.is_ok() && h.dwFlags.contains(HCF_HIGHCONTRASTON)).then(|| {
        let c = ground(unsafe { GetSysColor(COLOR_WINDOW) });
        contrast(c, Color::hex(0xffffff)) > contrast(c, Color::hex(0x000000))
    })
}

/// La couleur d'accent de Windows.
pub fn windows_accent() -> Option<Color> {
    // 0xAABBGGRR
    let v = reg_dword(w!(r"Software\Microsoft\Windows\DWM"), w!("AccentColor"))
        .or_else(|| reg_dword(w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent"), w!("AccentColorMenu")))?;
    Some(Color::hex(((v & 0xff) << 16) | (v & 0xff00) | ((v >> 16) & 0xff)))
}

fn reg_dword(key: windows::core::PCWSTR, name: windows::core::PCWSTR) -> Option<u32> {
    let (mut data, mut size) = (0u32, 4u32);
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, None, Some(&mut data as *mut u32 as *mut _), Some(&mut size)) };
    read.is_ok().then_some(data)
}

/// Sombre ou non : le réglage de l'appli (« dark », « light » ; le reste veut dire « comme Plume »), sinon le
/// choix de Plume Suite, sinon celui de Plume Web, sinon Windows.
pub fn decide_dark(app: &str, hub: Mode, web: Option<bool>, windows: impl FnOnce() -> bool) -> bool {
    match (Mode::parse(app), hub) {
        (Mode::Dark, _) => true,
        (Mode::Light, _) => false,
        (_, Mode::Dark) => true,
        (_, Mode::Light) => false,
        _ => web.unwrap_or_else(windows),
    }
}

/// L'accent : celui choisi dans Plume Suite, sinon celui de l'appli (`app`, None : celui du thème de Plume).
pub fn decide_accent(hub: Accent, app: Option<Color>, windows: impl FnOnce() -> Option<Color>) -> Option<Color> {
    match hub {
        Accent::Color(c) => Some(c),
        Accent::Windows => windows().or(app),
        Accent::Default => app,
    }
}

/// Sombre ou non, pour une appli dont le réglage de thème est `app` (« system » ou "" si elle n'en a pas).
pub fn dark(app: &str) -> bool {
    decide_dark(app, hub().mode, web().dark, windows_dark)
}

/// L'accent d'une appli dont la couleur propre est `app` : à mettre là où elle construit son thème, sauf quand la
/// personne a choisi une couleur dans l'appli même.
pub fn accent(app: Option<Color>) -> Option<Color> {
    decide_accent(hub().accent, app, windows_accent)
}

/// Le thème entier : réglage de l'appli, couleur propre de l'appli.
pub fn theme(app: &str, app_accent: Option<Color>) -> Theme {
    Theme::new(dark(app), accent(app_accent))
}

/// Glass is chosen in Plume Suite: every app then draws its surfaces as panes of glass (see `Theme::new`). Never in
/// an app that draws its own glass (`own_glass`).
pub fn glass() -> bool {
    hub().glass && !OWN_GLASS.load(std::sync::atomic::Ordering::Relaxed)
}

/// The Glass switch of Plume Suite as it is, also in an app that draws its own glass (to follow it there).
pub fn suite_glass() -> bool {
    hub().glass
}

static OWN_GLASS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// This app draws its own glass (Plume Music's Liquid glass): the shared glass never draws in it, so the two are
/// never seen at once. To call at start, before the first theme is made.
pub fn own_glass() {
    OWN_GLASS.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// La taille de l'interface choisie dans Plume Suite (1.0 : celle de Windows).
pub fn scale() -> f32 {
    hub().scale
}

/// Rapport de contraste entre deux couleurs opaques (1 à 21, selon les règles d'accessibilité du web).
pub fn contrast(a: Color, b: Color) -> f32 {
    fn lum(c: Color) -> f32 {
        let l = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * l(c.r) + 0.7152 * l(c.g) + 0.0722 * l(c.b)
    }
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_and_accents() {
        assert_eq!(
            (Mode::parse("Dark"), Mode::parse(" light "), Mode::parse("system"), Mode::parse("blue")),
            (Mode::Dark, Mode::Light, Mode::System, Mode::System)
        );
        for m in [Mode::System, Mode::Light, Mode::Dark] {
            assert_eq!(Mode::parse(m.code()), m);
        }
        assert_eq!(Accent::parse("windows"), Accent::Windows);
        assert_eq!(Accent::parse("#0F766E"), Accent::Color(Color::hex(0x0f766e)));
        for bad in ["", "red", "#12345", "#gggggg", "default"] {
            assert_eq!(Accent::parse(bad), Accent::Default, "{bad}");
        }
        assert_eq!(Accent::Color(Color::hex(0x0f766e)).code().as_deref(), Some("#0f766e"));
        assert_eq!((Accent::Default.code(), Accent::Windows.code().as_deref()), (None, Some("windows")));
    }

    #[test]
    fn a_settings_file() {
        let c = parse(r##"{"lang":"fr","theme":"dark","accent":"#dc2626","scale":1.25}"##);
        assert_eq!(c, Choice { mode: Mode::Dark, accent: Accent::Color(Color::hex(0xdc2626)), scale: 1.25, glass: false });
        assert_eq!(parse(r#"{"accent":"windows"}"#).accent, Accent::Windows);
        // bad values, or no file: the defaults
        for bad in ["", "not json", "[1,2]", r#"{"theme":3,"accent":false,"scale":"big"}"#, r#"{"scale":9}"#, r#"{"scale":0.2}"#, r#"{"scale":-1}"#] {
            assert_eq!(parse(bad), Choice::default(), "{bad}");
        }
        assert_eq!(parse("\u{feff}{\"scale\":1.1}").scale, 1.1);
        for s in SCALES {
            assert_eq!(clean_scale(s as f64), s);
        }
        assert_eq!(clean_scale(f64::NAN), 1.0);
    }

    #[test]
    fn plume_web() {
        let w = parse_web(r##"{"cfg":{"theme":"light","accent":"#ff0000"},"tabs":[]}"##);
        assert_eq!(w, Web { dark: Some(false), accent: Some(Color::hex(0xff0000)) });
        assert_eq!(parse_web(r#"{"cfg":{"theme":"system"}}"#), Web::default());
        assert_eq!(parse_web("oops"), Web::default());
    }

    #[test]
    fn order_of_precedence() {
        let never = || panic!("Windows is not asked");
        // the app's own setting first
        assert!(decide_dark("dark", Mode::Light, Some(false), never));
        assert!(!decide_dark("light", Mode::Dark, Some(true), never));
        // then Plume Suite
        assert!(decide_dark("system", Mode::Dark, Some(false), never));
        assert!(!decide_dark("", Mode::Light, Some(true), never));
        // then Plume Web
        assert!(decide_dark("auto", Mode::System, Some(true), never));
        // then Windows
        assert!(decide_dark("system", Mode::System, None, || true));
        assert!(!decide_dark("system", Mode::System, None, || false));

        let (app, red, win) = (Some(Color::hex(0x123456)), Color::hex(0xdc2626), Color::hex(0x0078d4));
        let no = || -> Option<Color> { panic!("Windows is not asked") };
        assert_eq!(decide_accent(Accent::Color(red), app, no), Some(red));
        assert_eq!(decide_accent(Accent::Default, app, no), app);
        assert_eq!(decide_accent(Accent::Default, None, no), None);
        assert_eq!(decide_accent(Accent::Windows, app, || Some(win)), Some(win));
        // Windows says nothing: the app's own
        assert_eq!(decide_accent(Accent::Windows, app, || None), app);
    }

    #[test]
    fn env_override() {
        // the only test of this crate that touches these variables or the cache (LOCALAPPDATA: with lang's, one at a time)
        let _env = crate::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("plume-look-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Plume").join("Suite")).unwrap();
        std::fs::write(dir.join("Plume").join("Suite").join("settings.json"), r##"{"theme":"light","accent":"#15803d","scale":1.1}"##).unwrap();
        unsafe {
            std::env::set_var("LOCALAPPDATA", &dir);
            std::env::remove_var("PLUME_SUITE_THEME");
            std::env::remove_var("PLUME_SUITE_ACCENT");
            std::env::remove_var("PLUME_SUITE_SCALE");
        }
        reload();
        assert_eq!(hub(), Choice { mode: Mode::Light, accent: Accent::Color(Color::hex(0x15803d)), scale: 1.1, glass: false });
        assert!(!dark("system") && dark("dark"));
        assert_eq!(accent(Some(Color::hex(0x123456))), Some(Color::hex(0x15803d)));
        assert_eq!(scale(), 1.1);
        // the variables win over the file
        unsafe {
            std::env::set_var("PLUME_SUITE_THEME", "dark");
            std::env::set_var("PLUME_SUITE_ACCENT", "default");
            std::env::set_var("PLUME_SUITE_SCALE", "1.5");
        }
        // read once: nothing changes before a reload
        assert_eq!(scale(), 1.1);
        reload();
        assert_eq!(hub(), Choice { mode: Mode::Dark, accent: Accent::Default, scale: 1.5, glass: false });
        assert!(dark("") && !dark("light"));
        assert_eq!(theme("system", Some(Color::hex(0x123456))).accent, Color::hex(0x123456));
        // a bad variable: ignored (theme) or the default (scale)
        unsafe {
            std::env::set_var("PLUME_SUITE_THEME", "purple");
            std::env::set_var("PLUME_SUITE_SCALE", "huge");
        }
        reload();
        assert_eq!((hub().mode, hub().scale), (Mode::Light, 1.1));
        unsafe {
            std::env::remove_var("PLUME_SUITE_THEME");
            std::env::remove_var("PLUME_SUITE_ACCENT");
            std::env::remove_var("PLUME_SUITE_SCALE");
        }
        reload();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn swatches_are_readable() {
        let white = Color::hex(0xffffff);
        let (light, dark) = (Theme::light(), Theme::dark());
        for (rgb, name) in SWATCHES {
            let c = Color::hex(rgb);
            // white text on the accent (buttons, chosen chips): AA for normal text
            assert!(contrast(white, c) >= 4.5, "{name}: white text {}", contrast(white, c));
            // the accent seen on the window's background, light and dark (switches, rings, icons)
            assert!(contrast(c, light.bg) >= 4.0, "{name} on light {}", contrast(c, light.bg));
            assert!(contrast(c, dark.bg) >= 3.0, "{name} on dark {}", contrast(c, dark.bg));
        }
        // all different, and none is Plume's own blue (that is the "Plume's default" choice)
        for (i, a) in SWATCHES.iter().enumerate() {
            assert!(SWATCHES[i + 1..].iter().all(|b| b.0 != a.0 && b.1 != a.1));
            assert!(a.0 != 0x0a84ff && a.0 != 0x007aff);
        }
        assert!((contrast(white, Color::hex(0)) - 21.0).abs() < 0.01);
    }
}
