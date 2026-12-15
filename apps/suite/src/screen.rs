//! L'écran des nouveautés : « Plume Suite 1.3.0 is here », une grande image par nouveauté avec son titre et sa phrase,
//! les applications concernées, et mettre à jour, remettre à demain ou ignorer. Le même, une fois la mise à jour faite :
//! « You now have 1.3.0 ». Il prend la place de la liste dans la fenêtre de Plume Suite.
//! When the version has a video, it is the first slide (video_slide.rs).

use crate::{
    apps::{ALL, App},
    i18n::fill,
    news::{self, News, Part},
    startup,
    state::{State, local_now},
    ui::{Hub, Id, SUITE_LOGO, Upd},
};
use plume_ui::{Align, Button, Canvas, Color, Cx, Event, Font, PaintCx, Rect, icons, m, rect};
use std::time::{Duration, Instant};
use windows::{
    Win32::{
        Graphics::Direct2D::{Common::D2D_RECT_F, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_LAYER_PARAMETERS, D2D1_ROUNDED_RECT},
        UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW},
    },
    core::{BOOL, Interface},
};

pub const NEWS_TIMER: usize = 2;
const SLIDE: Duration = Duration::from_millis(340);
/// Hauteur de l'en-tête, des points, de la rangée des applications, et marge.
const HEAD_H: f32 = 64.0;
const DOTS_H: f32 = 28.0;
const APPS_H: f32 = 44.0;
const PAD: f32 = 28.0;
/// Ce qui a été manqué : la part visible sous les images (son titre), et la largeur de ses cartes.
const PEEK: f32 = 48.0;
const MISSED_W: f32 = 760.0;

/// L'écran ouvert.
pub struct Screen {
    pub version: String,
    pub idx: usize,
    /// L'image qui s'en va, depuis quand, et le sens (1 : vers la suivante).
    from: Option<(usize, Instant, f32)>,
    shown: Instant,
    /// L'avance automatique : jusqu'à ce que la personne y touche (ou deux tours).
    pub auto: bool,
    moves: usize,
    /// Le glissement en cours : où il a commencé, de combien.
    drag: Option<(f32, f32)>,
    wheel: f32,
    wheel_at: Instant,
    pub notes_scroll: f32,
    notes_room: f32,
    /// La page qui défile quand il y a ce qui a été manqué sous les images : où elle en est, jusqu'où elle va, où
    /// commence la section.
    pub page: f32,
    pub page_room: f32,
    missed_at: f32,
    /// Hauteurs des phrases manquées, pour une largeur, une langue et des nouveautés données.
    missed_h: Option<(f32, usize, u64, Vec<f32>)>,
}

/// L'avance automatique s'arrête quand Windows ne montre pas d'animations.
fn reduced_motion() -> bool {
    if cfg!(feature = "test-hook") && std::env::var_os("PLUME_SUITE_REDUCED_MOTION").is_some() {
        return true;
    }
    let mut on = BOOL(1);
    let r = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut BOOL as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    r.is_ok() && !on.as_bool()
}

/// Le temps passé sur chaque image.
fn pause() -> Duration {
    let test = if cfg!(feature = "test-hook") { std::env::var("PLUME_SUITE_NEWS_MS").ok().and_then(|v| v.parse().ok()) } else { None };
    Duration::from_millis(test.unwrap_or(7_000))
}

/// Dessine dans un rectangle à coins arrondis.
pub(crate) fn rounded(c: &mut Canvas, q: Rect, radius: f32, body: impl FnOnce(&mut Canvas)) {
    let rt = c.target();
    let rf = D2D_RECT_F { left: q.x, top: q.y, right: q.right(), bottom: q.bottom() };
    let geo = unsafe { c.gfx.d2d.CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT { rect: rf, radiusX: radius, radiusY: radius }) };
    let Some(geo) = geo.ok().and_then(|g| g.cast().ok()) else {
        c.clip(q);
        body(c);
        return c.unclip();
    };
    unsafe {
        let mut p = D2D1_LAYER_PARAMETERS {
            contentBounds: rf,
            geometricMask: std::mem::ManuallyDrop::new(Some(geo)),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            opacity: 1.0,
            ..Default::default()
        };
        p.maskTransform.M11 = 1.0;
        p.maskTransform.M22 = 1.0;
        rt.PushLayer(&p, None);
        body(c);
        rt.PopLayer();
        // les paramètres gardent une référence sur la forme : la rendre
        std::mem::ManuallyDrop::drop(&mut p.geometricMask);
    }
}

/// Ce qu'il y a en bas à droite.
enum Right {
    Buttons(Vec<(&'static str, bool, Id)>),
    /// Un texte, et une barre de progression.
    Progress(String, Option<u32>),
}

impl Hub {
    // ───────────────────────── chargement, ouverture ─────────────────────────

    /// Charge les nouveautés d'une version sur un autre fil (une seule fois).
    fn load_news(&mut self, version: &str) {
        if self.news.as_ref().is_some_and(|n| n.version == version && (!n.done || n.has_content())) {
            return;
        }
        // (the video belonged to the news before)
        self.video_stop();
        self.news = Some(News::new(version));
        self.news_gen += 1;
        // avant que l'écran ne note cette version comme vue
        let since = news::since(&State::load().seen, plume_update::VERSION, version);
        let (number, dark, version, sender) = (self.news_gen, self.theme.dark, version.to_string(), self.win.sender());
        std::thread::spawn(move || {
            news::load(&version, since.as_deref(), dark, &mut |part| {
                sender.send(move |h, cx| {
                    if let Some(hub) = h.as_any().downcast_mut::<Hub>() {
                        hub.news_part(number, part, cx);
                    }
                });
            });
        });
    }

    fn news_part(&mut self, number: u64, part: Part, cx: &mut Cx) {
        if number != self.news_gen {
            return;
        }
        let Some(news) = &mut self.news else { return };
        let ready = !matches!(part, Part::Picture(..) | Part::Missed(..));
        news.add(part);
        let (version, content) = (news.version.clone(), news.has_content());
        if ready && self.news_wanted.as_ref() == Some(&version) {
            self.news_wanted = None;
            // une installation ou une question en cours ne se fait pas couvrir ; le bandeau reste
            let quiet = self.busy.is_none() && self.confirm.is_none() && self.explain.is_none();
            if quiet && (content || version != plume_update::VERSION) {
                self.open_screen(&version, cx);
            }
        }
        cx.repaint();
    }

    /// Une nouvelle version vient d'être trouvée : l'écran s'ouvre dès que ses textes sont là (une fois par lancement,
    /// et pas si la personne l'a ignorée ou remise à demain).
    pub fn offer(&mut self, tag: &str) {
        let Some(v) = plume_update::whatsnew::clean_version(tag) else { return };
        if !self.offered && self.screen.is_none() && State::load().offers(&v, local_now()) {
            self.offered = true;
            self.news_wanted = Some(v.clone());
            self.load_news(&v);
        }
    }

    /// Après une mise à jour : ses nouveautés, une fois. `now` : elle vient de se finir, l'écran s'ouvre tout de suite.
    pub fn after_update(&mut self, now: bool) {
        let v = plume_update::VERSION;
        let state = State::load();
        if now {
            self.load_news(v);
            self.set_screen(v);
        } else if state.unseen(v) {
            self.news_wanted = Some(v.into());
            self.load_news(v);
        } else if state.seen.is_empty() {
            State::change(|s| s.seen = v.into());
        }
    }

    /// Les nouveautés que `--startup` a déjà chargées.
    pub fn show_found(&mut self, found: startup::Found) {
        self.from_startup = true;
        self.offered = true;
        let v = found.news.version.clone();
        self.upd = match found.tag {
            Some(tag) => Upd::Available(tag),
            None => Upd::UpToDate,
        };
        self.news_gen += 1;
        self.video_stop();
        self.news = Some(found.news);
        self.set_screen(&v);
    }

    fn set_screen(&mut self, version: &str) {
        if version == plume_update::VERSION {
            State::change(|s| s.seen = version.into());
        }
        if self.video.as_ref().is_some_and(|v| v.version != version) {
            self.video_stop();
        }
        let now = Instant::now();
        self.screen = Some(Screen {
            version: version.into(),
            idx: 0,
            from: None,
            shown: now,
            auto: !reduced_motion(),
            moves: 0,
            drag: None,
            wheel: 0.0,
            wheel_at: now,
            notes_scroll: 0.0,
            notes_room: 0.0,
            page: 0.0,
            page_room: 0.0,
            missed_at: 0.0,
            missed_h: None,
        });
        self.hover = None;
        self.win.timer(NEWS_TIMER, Some(250));
    }

    fn open_screen(&mut self, version: &str, cx: &mut Cx) {
        self.set_screen(version);
        cx.repaint();
    }

    /// Le lien « What's new » : les nouveautés de la version proposée, sinon de celle-ci.
    pub fn whats_new(&mut self, cx: &mut Cx) {
        let tag = match &self.upd {
            Upd::Available(t) | Upd::Downloading(t, _) => t.clone(),
            // une mise à jour qui n'a pas abouti : ses nouveautés sont toujours là
            Upd::Failed(_) if self.news.is_some() => self.news.as_ref().map(|n| n.version.clone()).unwrap_or_default(),
            _ => plume_update::VERSION.into(),
        };
        let Some(v) = plume_update::whatsnew::clean_version(&tag) else { return };
        self.news_wanted = None;
        self.load_news(&v);
        self.open_screen(&v, cx);
    }

    /// Revenir à la liste des applications.
    pub fn close_screen(&mut self, cx: &mut Cx) {
        self.screen = None;
        self.hover = None;
        self.from_startup = false;
        // the video stops with its screen (and its download, if any)
        self.video_stop();
        cx.timer(NEWS_TIMER, None);
        cx.repaint();
    }

    /// L'écran a fait son travail : la fenêtre ouverte au démarrage se ferme, celle de la personne revient à sa liste.
    fn leave_screen(&mut self, cx: &mut Cx) {
        if self.from_startup {
            cx.after(|w| w.close());
        } else {
            self.close_screen(cx);
        }
    }

    /// L'écran propose une version qui n'est pas installée.
    pub fn screen_is_new(&self) -> bool {
        self.upd != Upd::Done && self.screen.as_ref().is_some_and(|s| plume_update::newer(&s.version, plume_update::VERSION))
    }

    /// « Plus tard » (aussi : fermer la fenêtre ouverte au démarrage sans répondre).
    pub fn postpone(&mut self) {
        if let Some(v) = self.screen.as_ref().map(|s| s.version.clone()) {
            State::change(|s| s.later = Some((v, local_now())));
        }
    }

    pub fn screen_act(&mut self, id: Id, cx: &mut Cx) {
        match id {
            Id::Later => {
                self.postpone();
                self.leave_screen(cx);
            }
            Id::Skip => {
                if let Some(v) = self.screen.as_ref().map(|s| s.version.clone()) {
                    State::change(|s| s.skipped = v);
                }
                self.leave_screen(cx);
            }
            Id::GotIt => self.leave_screen(cx),
            Id::Back => self.close_screen(cx),
            Id::Prev => self.turn(-1, cx),
            Id::Next => self.turn(1, cx),
            Id::Dot(k) => self.go(k, cx),
            Id::FullNotes => {
                if let Some(s) = self.screen.as_ref() {
                    self.open_link(plume_update::whatsnew::notes_page(&s.version));
                }
            }
            Id::MissedMore => self.open_link(plume_update::whatsnew::NOTES.to_string()),
            Id::Missed => {
                if let Some(s) = &mut self.screen {
                    s.page = s.missed_at.min(s.page_room);
                }
                self.hover = None;
            }
            _ => {}
        }
    }

    fn open_link(&mut self, page: String) {
        // les essais notent l'adresse sans ouvrir le navigateur
        if !plume_update::whatsnew::test_feed() {
            self.win.open(&page);
        }
        self.settings_link = Some(page);
    }

    /// L'écran défile : des nouveautés en images, et ce qui a été manqué dessous.
    fn paged(&self) -> bool {
        self.news.as_ref().is_some_and(|n| n.manifest.is_some() && n.missed.is_some())
    }

    // ───────────────────────── avancer ─────────────────────────

    /// The slides: the video first (when the version has one), then one per new thing.
    fn count(&self) -> usize {
        self.news.as_ref().map_or(0, |n| n.items().len() + n.video().is_some() as usize)
    }

    /// La personne a touché à l'écran : plus d'avance automatique.
    pub(crate) fn touched(&mut self) {
        if let Some(s) = &mut self.screen {
            s.auto = false;
        }
    }

    fn turn(&mut self, d: i32, cx: &mut Cx) {
        let n = self.count() as i32;
        if n > 1
            && let Some(s) = &self.screen
        {
            let k = (s.idx as i32 + d).rem_euclid(n) as usize;
            self.touched();
            self.slide_to(k, d as f32, 0.0);
            cx.repaint();
        }
    }

    fn go(&mut self, k: usize, cx: &mut Cx) {
        self.touched();
        if let Some(s) = &self.screen
            && k < self.count()
            && k != s.idx
        {
            let d = if k > s.idx { 1.0 } else { -1.0 };
            self.slide_to(k, d, 0.0);
        }
        cx.repaint();
    }

    /// `done` : la part du chemin déjà faite par le doigt (0 à 1).
    fn slide_to(&mut self, k: usize, dir: f32, done: f32) {
        // leaving the video's slide pauses it
        if k != 0 && self.on_video_slide() {
            self.video_pause();
        }
        if let Some(s) = &mut self.screen {
            // reprendre là où le doigt a laissé l'image : l'inverse de la courbe du glissement
            let t = 1.0 - (1.0 - done.clamp(0.0, 0.95)).powf(1.0 / 3.0);
            let start = Instant::now() - SLIDE.mul_f32(t);
            s.from = (!reduced_motion()).then_some((s.idx, start, dir));
            s.idx = k;
            s.shown = Instant::now();
        }
    }

    fn tick(&mut self, cx: &mut Cx) {
        let n = self.count();
        let hovered = matches!(self.hover, Some(Id::Slide | Id::Prev | Id::Next | Id::Dot(_)));
        let small = self.win.is_minimized();
        // never away from a video that downloads, opens or plays
        let video = self.on_video_slide() && self.video_busy();
        let Some(s) = &mut self.screen else { return };
        if !s.auto || n < 2 {
            if !s.auto {
                cx.timer(NEWS_TIMER, None);
            }
            return;
        }
        if hovered || small || video {
            s.shown = Instant::now();
            return;
        }
        if s.shown.elapsed() >= pause() {
            s.moves += 1;
            let k = (s.idx + 1) % n;
            // deux tours, puis plus rien ne bouge
            if s.moves >= 2 * n {
                s.auto = false;
            }
            self.slide_to(k, 1.0, 0.0);
            cx.repaint();
        }
    }

    /// Les événements que l'écran prend pour lui. Faux : la fenêtre les traite comme d'habitude.
    pub fn screen_event(&mut self, ev: &Event, cx: &mut Cx) -> bool {
        // the video's own: its drags, its timer, its keys
        if self.video_mouse(ev, cx) {
            return true;
        }
        if let Event::Key { vk, .. } = *ev
            && self.video_key(vk, cx)
        {
            return true;
        }
        let n = self.count();
        let width = self.slide_rect.w.max(1.0);
        match *ev {
            Event::Timer(NEWS_TIMER) => self.tick(cx),
            Event::MouseDown { p, button: Button::Left, .. } if n > 1 && self.hits.at(p) == Some(&Id::Slide) => {
                self.touched();
                if let Some(s) = &mut self.screen {
                    s.from = None;
                    s.drag = Some((p.x, 0.0));
                }
                cx.capture(true);
            }
            Event::MouseMove { p, .. } if self.screen.as_ref().is_some_and(|s| s.drag.is_some()) => {
                if let Some((x, dx)) = self.screen.as_mut().and_then(|s| s.drag.as_mut()) {
                    *dx = (p.x - *x).clamp(-width, width);
                }
                cx.repaint();
            }
            Event::MouseUp { button: Button::Left, .. } if self.screen.as_ref().is_some_and(|s| s.drag.is_some()) => {
                cx.capture(false);
                let dx = self.screen.as_mut().and_then(|s| s.drag.take()).map_or(0.0, |d| d.1);
                if dx.abs() > (width * 0.12).min(70.0) {
                    let (d, idx) = (if dx < 0.0 { 1 } else { -1 }, self.screen.as_ref().map_or(0, |s| s.idx));
                    let k = (idx as i32 + d).rem_euclid(n.max(1) as i32) as usize;
                    self.slide_to(k, d as f32, dx.abs() / width);
                } else if dx.abs() < 6.0 && self.on_video_slide() {
                    // a click on the video (not a drag): play, pause
                    self.video_toggle(cx);
                }
                cx.repaint();
            }
            // une autre fenêtre passe devant pendant un glissement : le relâchement n'arrivera pas
            Event::Active(false) => {
                if let Some(s) = &mut self.screen {
                    s.drag = None;
                }
                return false;
            }
            Event::Wheel { dx, dy, .. } => {
                let paged = self.paged();
                let Some(s) = &mut self.screen else { return true };
                if n == 0 {
                    s.notes_scroll = (s.notes_scroll - dy * 72.0).clamp(0.0, s.notes_room);
                } else if paged && dy != 0.0 {
                    // une page qui défile : la molette la fait défiler, le pavé tactile de côté tourne les images
                    s.page = (s.page - dy * 72.0).clamp(0.0, s.page_room);
                    self.hover = None;
                } else if s.wheel_at.elapsed() > Duration::from_millis(350) {
                    // un cran de molette (ou un balayage du pavé tactile) : une image
                    s.wheel += dx - dy;
                    if s.wheel.abs() >= 0.9 {
                        let d = if s.wheel > 0.0 { 1 } else { -1 };
                        (s.wheel, s.wheel_at) = (0.0, Instant::now());
                        self.turn(d, cx);
                    }
                }
                cx.repaint();
            }
            Event::Key { vk, .. } => {
                let paged = self.paged();
                let page = if paged { (self.view.h - 60.0).max(60.0) } else { 300.0 };
                if (n == 0 || paged)
                    && let Some(s) = &mut self.screen
                {
                    let d = match vk {
                        0x26 => -40.0,
                        0x28 => 40.0,
                        0x21 => -page,
                        0x22 => page,
                        0x24 => -f32::MAX,
                        0x23 => f32::MAX,
                        _ => 0.0,
                    };
                    if paged {
                        s.page = (s.page + d).clamp(0.0, s.page_room);
                    } else {
                        s.notes_scroll = (s.notes_scroll + d).clamp(0.0, s.notes_room);
                    }
                }
                match vk {
                    // la page a défilé ; les flèches de côté tournent toujours les images
                    0x21..=0x24 | 0x26 | 0x28 if paged => {}
                    0x25 | 0x21 | 0x26 => self.turn(-1, cx),
                    0x27 | 0x22 | 0x28 | 0x20 => self.turn(1, cx),
                    0x24 => self.go(0, cx),
                    0x23 => self.go(n.saturating_sub(1), cx),
                    // Échap : comme « Plus tard » au démarrage, sinon retour à la liste
                    0x1B if self.from_startup => {
                        if self.screen_is_new() {
                            self.postpone();
                        }
                        self.leave_screen(cx);
                    }
                    0x1B => self.close_screen(cx),
                    _ => return false,
                }
                cx.repaint();
            }
            _ => return false,
        }
        true
    }

    // ───────────────────────── dessin ─────────────────────────

    /// Une cible de l'écran, pour la part qui s'en voit (la page défile sous l'en-tête et le bas).
    pub(crate) fn hit(&mut self, r: Rect, id: Id) {
        let r = r.intersect(&self.view);
        if !r.is_empty() {
            self.hits.add(r, id);
        }
    }

    /// Un interrupteur et son texte, d'au plus `room` de large (au-delà, il finit par « … »). Rend la largeur prise.
    pub fn switch(&mut self, c: &mut Canvas, x: f32, y: f32, label: &str, font: Font, room: f32) -> f32 {
        let t = self.theme.clone();
        let on = self.startup_on;
        let lw = c.text_width(label, font).min(room.max(40.0));
        let hot = self.hover == Some(Id::Startup);
        let pill = rect(x, y + 2.0, 36.0, 20.0);
        let base = if on { t.accent } else { t.solid2.mix(t.t1, 0.18) };
        c.fill_round(pill, 10.0, if hot { base.mix(Color::hex(0xffffff), 0.1) } else { base });
        c.fill_round(rect(if on { pill.right() - 18.0 } else { pill.x + 2.0 }, pill.y + 2.0, 16.0, 16.0), 8.0, Color::hex(0xffffff));
        c.text(label, rect(x + 46.0, y, lw + 4.0, 24.0), font, if hot { t.t1 } else { t.t2 }, Align::Left);
        self.hits.add(rect(x, y, 46.0 + lw, 24.0), Id::Startup);
        46.0 + lw
    }

    /// L'image (ou le logo) de la diapositive `k` : la vidéo d'abord, quand la version en a une, puis une par nouveauté.
    fn paint_slide(&mut self, c: &mut Canvas, k: usize, q: Rect) {
        let t = self.theme.clone();
        let k = match (self.has_video(), k) {
            (true, 0) => return self.paint_video_picture(c, q),
            (true, k) => k - 1,
            (false, k) => k,
        };
        let Some(news) = &self.news else { return };
        let Some(item) = news.items().get(k) else { return };
        let logo = item.app.map_or(SUITE_LOGO, |a| a as usize);
        if let Some(p) = news.pictures.get(k).cloned().flatten() {
            let s = (q.w / p.w as f32).max(q.h / p.h as f32);
            let (w, h) = (p.w as f32 * s, p.h as f32 * s);
            let r = rect(q.x + (q.w - w) / 2.0, q.y + (q.h - h) / 2.0, w, h);
            let wic = c.gfx.wic.clone();
            return c.image(1_000 + self.news_gen * 64 + k as u64, r, 1.0, || p.source(&wic));
        }
        c.gradient_v(q, t.accent.fade(0.30).over(t.solid), t.accent.fade(0.08).over(t.solid));
        let side = (q.h * 0.36).clamp(56.0, 150.0);
        self.logo(c, logo, q.centered(side, side));
    }

    /// Each slide's logo, title and sentence: the video first (the screen's own words when the version gives none),
    /// then the new things.
    fn slides(&self, lang: usize) -> Vec<(usize, String, String)> {
        let Some(news) = &self.news else { return vec![] };
        let mut out = vec![];
        if let Some(v) = news.video() {
            let pick = |t: &[String; 2], own: &str| if t[lang].is_empty() { own.to_string() } else { t[lang].clone() };
            out.push((SUITE_LOGO, pick(&v.title, self.s.video_title), pick(&v.text, self.s.video_text)));
        }
        out.extend(news.items().iter().map(|i| (i.app.map_or(SUITE_LOGO, |a| a as usize), i.title[lang].clone(), i.text[lang].clone())));
        out
    }

    /// Les images, les flèches, le titre, la phrase et les points.
    fn paint_items(&mut self, c: &mut Canvas, cx: &mut PaintCx, area: Rect) {
        let t = self.theme.clone();
        let lang = self.s.fr as usize;
        let items = self.slides(lang);
        let n = items.len();
        if n == 0 {
            return;
        }
        let Some(s) = &mut self.screen else { return };
        s.idx = s.idx.min(n - 1);
        let (idx, from, drag) = (s.idx, s.from, s.drag);
        // la largeur de l'image dépend de la hauteur qui reste, qui dépend de celle des phrases : deux passes suffisent
        let gutter = if area.w > 620.0 { 60.0 } else { 0.0 };
        let full = area.w - 2.0 * gutter;
        let mut pw = full;
        let mut text_h = 0.0f32;
        for _ in 0..2 {
            text_h = items.iter().map(|i| c.text_height(&i.2, pw - 58.0, Font::Body)).fold(18.0, f32::max).min(76.0);
            let room = (area.h - 16.0 - 26.0 - text_h - 10.0 - DOTS_H).max(90.0);
            pw = full.min(room * 16.0 / 9.0);
        }
        let ph = pw * 9.0 / 16.0;
        let used = ph + 16.0 + 26.0 + text_h + 10.0 + DOTS_H;
        let frame = rect((area.x + (area.w - pw) / 2.0).round(), (area.y + ((area.h - used) / 2.0).max(0.0)).round(), pw.round(), ph.round());
        self.slide_rect = frame;
        // ce qui glisse : l'ancienne image s'en va, la nouvelle arrive
        let (a, b) = match (from, drag) {
            (_, Some((_, dx))) if n > 1 && dx != 0.0 => {
                let d = if dx < 0.0 { 1 } else { -1 };
                let other = (idx as i32 + d).rem_euclid(n as i32) as usize;
                (Some((idx, dx)), Some((other, dx + d as f32 * frame.w)))
            }
            (Some((old, at, dir)), None) if at.elapsed() < SLIDE => {
                let p = at.elapsed().as_secs_f32() / SLIDE.as_secs_f32();
                let e = 1.0 - (1.0 - p).powi(3);
                cx.animate = true;
                (Some((old, -dir * e * frame.w)), Some((idx, dir * (1.0 - e) * frame.w)))
            }
            _ => (None, Some((idx, 0.0))),
        };
        if drag.is_none()
            && !cx.animate
            && let Some(s) = &mut self.screen
        {
            s.from = None;
        }
        c.fill_round(frame, 16.0, t.solid);
        rounded(c, frame, 16.0, |c| {
            for (k, dx) in [a, b].into_iter().flatten() {
                self.paint_slide(c, k, frame.offset(dx, 0.0));
            }
        });
        c.stroke_round(frame, 16.0, t.ring, 1.0);
        self.hit(frame, Id::Slide);
        // over the video at rest: its button, progress, sentence or controls (their hits above the slide's)
        if a.is_none() && idx == 0 && self.has_video() {
            self.paint_video_overlay(c, frame);
        }
        if n > 1 {
            for (id, left) in [(Id::Prev, true), (Id::Next, false)] {
                let x = match (left, gutter > 0.0) {
                    (true, true) => frame.x - 52.0,
                    (false, true) => frame.right() + 12.0,
                    (true, false) => frame.x + 10.0,
                    (false, false) => frame.right() - 50.0,
                };
                let r = rect(x, frame.y + (frame.h - 40.0) / 2.0, 40.0, 40.0);
                let hot = self.hover == Some(id);
                // posée sur l'image quand la place manque : un fond plein, pour rester lisible
                let bg = if gutter > 0.0 { if hot { t.fill2 } else { t.fill } } else { t.solid.fade(if hot { 1.0 } else { 0.88 }) };
                c.fill_round(r, 20.0, bg);
                c.icon(if left { &icons::BACK } else { &icons::FORWARD }, r.centered(16.0, 16.0), t.t1);
                self.hit(r, id);
            }
        }
        // le titre et la phrase, sous le bord gauche de l'image
        let (logo, title, text) = &items[idx];
        let y = frame.bottom() + 16.0;
        self.logo(c, *logo, rect(frame.x, y + 2.0, 42.0, 42.0));
        let (tx, tw) = (frame.x + 56.0, frame.w - 58.0);
        c.text(title, rect(tx, y, tw, 24.0), Font::Large, t.t1, Align::Left);
        let body = rect(tx, y + 26.0, tw, text_h + 2.0);
        c.clip(body);
        c.text_block(text, body, Font::Body, t.t2);
        c.unclip();
        // les points : celui de l'image montrée s'allonge
        if n > 1 {
            let step = 16.0;
            let dy = y + 26.0 + text_h + 10.0 + DOTS_H / 2.0;
            let mut x = area.x + (area.w - (n as f32 * step + 14.0)) / 2.0;
            for k in 0..n {
                let here = k == idx;
                let w = if here { 22.0 } else { 8.0 };
                let hot = self.hover == Some(Id::Dot(k));
                let ink = match (here, hot) {
                    (true, _) => t.accent,
                    (_, true) => t.t2,
                    _ => t.t4,
                };
                c.fill_round(rect(x, dy - 4.0, w, 8.0), 4.0, ink);
                self.hit(rect(x - 4.0, dy - 12.0, w + 8.0, 24.0), Id::Dot(k));
                x += w + 8.0;
            }
        }
    }

    /// Pas de manifeste : le texte des notes de version, qui défile. Ou l'attente, ou rien.
    fn paint_notes(&mut self, c: &mut Canvas, area: Rect) {
        let t = self.theme.clone();
        let (notes, done) = self.news.as_ref().map_or((None, true), |n| (n.notes.clone(), n.done));
        let w = area.w.min(760.0);
        let card = rect((area.x + (area.w - w) / 2.0).round(), area.y, w, (area.h - 12.0).max(60.0));
        c.fill_round(card, 18.0, t.card);
        c.stroke_round(card, 18.0, t.sep, 1.0);
        let Some(text) = notes else {
            let msg = if done { self.s.news_nothing } else { self.s.news_loading };
            let tw = c.text_width(msg, Font::Body).min(card.w - 60.0);
            let th = c.text_height(msg, tw + 2.0, Font::Body);
            c.text_block(msg, card.centered(tw + 2.0, th), Font::Body, t.t3);
            return;
        };
        let inner = card.inset_xy(26.0, 20.0);
        let h = c.text_height(&text, inner.w, Font::Body);
        let room = (h - inner.h).max(0.0);
        let Some(s) = &mut self.screen else { return };
        s.notes_room = room;
        s.notes_scroll = s.notes_scroll.min(room);
        let scroll = s.notes_scroll;
        c.clip(inner);
        c.text_block(&text, rect(inner.x, inner.y - scroll, inner.w, h), Font::Body, t.t1.fade(0.86));
        c.unclip();
        if room > 1.0 {
            let bar = (inner.h * inner.h / h).max(30.0);
            c.fill_round(rect(card.right() - 11.0, inner.y + (inner.h - bar) * scroll / room, 5.0, bar), 2.5, t.t3.fade(0.45));
        }
    }

    /// Les applications concernées : leur logo, et leur nom quand la place le permet.
    fn paint_apps(&mut self, c: &mut Canvas, area: Rect) {
        let t = self.theme.clone();
        let apps: Vec<App> = self.news.as_ref().and_then(|n| n.manifest.as_ref()).map(|m| m.apps.clone()).unwrap_or_default();
        let label = self.s.news_apps;
        let short = |a: &App| a.name().trim_start_matches("Plume ").to_string();
        let lw = c.text_width(label, Font::Small) + 16.0;
        let names: Vec<f32> = apps.iter().map(|a| c.text_width(&short(a), Font::Small)).collect();
        let with_names = lw + names.iter().map(|w| 24.0 + 7.0 + w + 18.0).sum::<f32>();
        let bare = lw + apps.len() as f32 * 34.0;
        let named = with_names <= area.w;
        if apps.is_empty() || bare > area.w {
            return;
        }
        let mut x = (area.x + (area.w - if named { with_names } else { bare }) / 2.0).round();
        let cy = area.y + area.h / 2.0;
        c.text(label, rect(x, cy - 10.0, lw, 20.0), Font::Small, t.t3, Align::Left);
        x += lw;
        for (a, nw) in apps.iter().zip(names) {
            self.logo(c, *a as usize, rect(x, cy - 12.0, 24.0, 24.0));
            x += 24.0;
            if named {
                c.text(&short(a), rect(x + 7.0, cy - 10.0, nw + 4.0, 20.0), Font::Small, t.t2, Align::Left);
                x += 7.0 + nw + 18.0;
            } else {
                x += 10.0;
            }
        }
    }

    /// Les nouveautés, puis ce qui a été manqué : une page qui défile entre l'en-tête et le bas de l'écran.
    fn paint_page(&mut self, c: &mut Canvas, cx: &mut PaintCx, view: Rect, x: f32, w: f32) {
        let t = self.theme.clone();
        self.view = view;
        let scroll = self.screen.as_ref().map_or(0.0, |s| s.page);
        let top = view.y - scroll;
        c.clip(view);
        // les images comme sans la section, un peu moins hautes : le titre de la section se voit dessous
        let area = rect(x, top, w, (view.h - APPS_H - PEEK).max(160.0));
        self.paint_items(c, cx, area);
        self.paint_apps(c, rect(x, area.bottom(), w, APPS_H));
        let end = self.paint_missed(c, x, area.bottom() + APPS_H, w);
        c.unclip();
        let room = (end - top - view.h).max(0.0);
        if let Some(s) = &mut self.screen {
            s.missed_at = area.bottom() + APPS_H - top;
            s.page_room = room;
            // la fenêtre a grandi : la page revient (à l'image suivante)
            if s.page > room {
                s.page = room;
                cx.animate = true;
            }
        }
        if room > 1.0 {
            let track = view.inset_xy(0.0, 6.0);
            let h = (track.h * view.h / (view.h + room)).max(36.0);
            let at = track.y + (track.h - h) * scroll.min(room) / room;
            c.fill_round(rect(cx.w - 9.0, at, 5.0, h), 2.5, t.t3.fade(0.45));
        }
    }

    /// « Ce que vous avez manqué » : une carte par version sautée, ses nouveautés en titres et en phrases, sans images.
    /// Rend le bas de la section.
    fn paint_missed(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let t = self.theme.clone();
        let s = self.s;
        let lang = s.fr as usize;
        let Some(missed) = self.news.as_ref().and_then(|n| n.missed.clone()) else { return y };
        let cw = w.min(MISSED_W);
        let x = (x + (w - cw) / 2.0).round();
        let view = self.view;
        // le titre, sur une ligne (il se voit en entier sous les images) : un clic l'amène en haut
        let mut y = y + 10.0;
        let hot = self.hover == Some(Id::Missed);
        c.fill_round(rect(x, y + 2.0, 28.0, 28.0), 14.0, if hot { t.fill2 } else { t.fill });
        c.icon(&icons::CHEVRON_DOWN, rect(x + 6.0, y + 8.0, 16.0, 16.0), t.t1);
        let hw = c.text_width(s.news_missed, Font::Large).min(cw - 40.0);
        c.text(s.news_missed, rect(x + 40.0, y, hw + 4.0, 32.0), Font::Large, t.t1, Align::Left);
        let sub = rect(x + 40.0 + hw + 14.0, y + 1.0, cw - 40.0 - hw - 14.0, 32.0);
        c.text(&fill(s.news_missed_sub, &[("v", &missed.since)]), sub, Font::Small, t.t3, Align::Left);
        self.hit(rect(x, y, cw, 32.0), Id::Missed);
        y += 32.0 + 16.0;
        // les hauteurs des phrases ne changent qu'avec la largeur et la langue
        let tw = cw - 40.0 - 40.0;
        let key = (tw, lang, self.news_gen);
        let cached = self.screen.as_ref().and_then(|s| s.missed_h.as_ref()).filter(|h| (h.0, h.1, h.2) == key).map(|h| h.3.clone());
        let heights = cached.unwrap_or_else(|| {
            let all = missed.versions.iter().flat_map(|(_, m)| &m.items);
            let hs: Vec<f32> = all.map(|i| if i.text[lang].is_empty() { 0.0 } else { c.text_height(&i.text[lang], tw, Font::Body) }).collect();
            if let Some(s) = &mut self.screen {
                s.missed_h = Some((key.0, key.1, key.2, hs.clone()));
            }
            hs
        });
        let mut k = 0;
        for (version, m) in &missed.versions {
            let hs = heights.get(k..k + m.items.len()).unwrap_or(&[]);
            k += m.items.len();
            let card_h = 16.0 + 26.0 + hs.iter().map(|h| 12.0 + (22.0 + h).max(30.0)).sum::<f32>() + 18.0;
            let card = rect(x, y, cw, card_h);
            y += card_h + 12.0;
            // seules les cartes visibles sont dessinées
            if card.bottom() < view.y || card.y > view.bottom() {
                continue;
            }
            c.fill_round(card, 18.0, t.card);
            c.stroke_round(card, 18.0, t.sep, 1.0);
            let mut iy = card.y + 16.0;
            let name = format!("Plume Suite {version}");
            let nw = c.text_width(&name, Font::Title);
            c.text(&name, rect(x + 20.0, iy, cw - 40.0, 24.0), Font::Title, t.t1, Align::Left);
            // les applications concernées, à droite, autant qu'il en tient
            let fit = ((cw - 40.0 - nw - 16.0) / 26.0).max(0.0) as usize;
            let mut lx = card.right() - 20.0 - 20.0;
            for a in m.apps.iter().take(fit) {
                self.logo(c, *a as usize, rect(lx, iy + 2.0, 20.0, 20.0));
                lx -= 26.0;
            }
            iy += 26.0;
            for (item, h) in m.items.iter().zip(hs) {
                iy += 12.0;
                self.logo(c, item.app.map_or(SUITE_LOGO, |a| a as usize), rect(x + 20.0, iy + 1.0, 28.0, 28.0));
                c.text(&item.title[lang], rect(x + 60.0, iy, tw, 20.0), Font::BodyBold, t.t1, Align::Left);
                c.text_block(&item.text[lang], rect(x + 60.0, iy + 22.0, tw, h + 2.0), Font::Body, t.t2);
                iy += (22.0 + h).max(30.0);
            }
        }
        // les plus anciennes : les notes de version
        if missed.more > 0 {
            let label = if missed.more == 1 { s.news_missed_one.to_string() } else { fill(s.news_missed_more, &[("n", &missed.more.to_string())]) };
            let lw = c.text_width(&label, Font::Body);
            let kw = c.text_width(s.news_missed_all, Font::Body) + 4.0;
            c.text(&label, rect(x + 4.0, y + 2.0, lw + 4.0, 24.0), Font::Body, t.t3, Align::Left);
            // à la suite, ou dessous si la place manque
            let (kx, ky) = if lw + 12.0 + kw <= cw - 8.0 { (x + 4.0 + lw + 8.0, y + 2.0) } else { (x + 4.0, y + 28.0) };
            let r = rect(kx, ky, kw, 24.0);
            c.text(s.news_missed_all, r, Font::Body, if self.hover == Some(Id::MissedMore) { t.t1 } else { t.accent }, Align::Left);
            self.hit(r, Id::MissedMore);
            y = r.bottom() + 6.0;
        }
        y + 10.0
    }

    fn right_side(&self) -> Right {
        let s = self.s;
        if self.screen_is_new() {
            match &self.upd {
                Upd::Downloading(v, p) => {
                    return Right::Progress(fill(s.downloading, &[("v", v.trim_start_matches(['v', 'V'])), ("p", &p.to_string())]), Some(*p));
                }
                Upd::Installing => return Right::Progress(s.updating.into(), None),
                Upd::Failed(_) => return Right::Buttons(vec![(s.news_later, false, Id::Later), (s.retry, true, Id::Update)]),
                _ => return Right::Buttons(vec![(s.news_skip, false, Id::Skip), (s.news_later, false, Id::Later), (s.news_update, true, Id::Update)]),
            }
        }
        Right::Buttons(vec![(s.news_close, true, Id::GotIt)])
    }

    /// Le bas : l'interrupteur et les notes complètes à gauche, la réponse à droite. Rend sa hauteur.
    fn paint_bottom(&mut self, c: &mut Canvas, cx: &PaintCx) -> f32 {
        let t = self.theme.clone();
        let s = self.s;
        let right = self.right_side();
        let label_w = c.text_width(s.news_startup, Font::Small) + 46.0;
        let link_w = c.text_width(s.news_notes, Font::Small) + 4.0;
        let bar_w = 250.0f32;
        let right_w = match &right {
            Right::Buttons(b) => b.iter().map(|(l, ..)| c.text_width(l, Font::BodyBold) + 40.0 + 10.0).sum::<f32>(),
            Right::Progress(text, _) => c.text_width(text, Font::BodyBold).max(bar_w) + 10.0,
        };
        // l'interrupteur n'a de sens que pour la suite installée
        let left_w = if self.can_startup { label_w + 24.0 } else { 0.0 } + link_w;
        let two = left_w + right_w + 2.0 * PAD + 20.0 > cx.w;
        let h = if two { 106.0 } else { 70.0 };
        let y = cx.h - h;
        c.hline(0.0, y, cx.w, t.sep);
        let (ly, ry) = if two { (y + 14.0, y + 52.0) } else { (y + (h - 24.0) / 2.0, y + (h - 36.0) / 2.0) };
        let mut x = PAD;
        if self.can_startup {
            // in a narrow window its text gives way to the link (German, French at the smallest size)
            let room = cx.w - PAD - link_w - 24.0 - x - 46.0;
            x += self.switch(c, x, ly, s.news_startup, Font::Small, room) + 24.0;
        }
        // en anglais comme en français, le lien passe à droite s'il n'a pas la place de suivre
        if x + link_w > cx.w - 10.0 {
            x = cx.w - PAD - link_w;
        }
        let r = rect(x, ly, link_w, 24.0);
        c.text(s.news_notes, r, Font::Small, if self.hover == Some(Id::FullNotes) { t.t1 } else { t.accent }, Align::Left);
        self.hits.add(r, Id::FullNotes);
        match right {
            Right::Buttons(list) => {
                let mut x = cx.w - PAD;
                for (label, primary, id) in list.into_iter().rev() {
                    let w = c.text_width(label, Font::BodyBold) + 40.0;
                    x -= w;
                    self.button(c, rect(x, ry, w, 36.0), label, primary, Some(id));
                    x -= 10.0;
                }
            }
            Right::Progress(text, p) => {
                let w = right_w;
                let x = cx.w - PAD - w;
                c.text(&text, rect(x, ry, w, 20.0), Font::BodyBold, t.t1, Align::Right);
                let bar = rect(cx.w - PAD - w, ry + 26.0, w, 5.0);
                c.fill_round(bar, 2.5, t.fill2);
                let part = p.map_or(1.0, |p| p as f32 / 100.0);
                c.fill_round(rect(bar.x, bar.y, bar.w * part, bar.h), 2.5, t.accent);
            }
        }
        h
    }

    pub fn paint_screen(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        let t = self.theme.clone();
        let s = self.s;
        self.view = rect(0.0, m::TITLE_H, cx.w, (cx.h - m::TITLE_H).max(0.0));
        let Some(version) = self.screen.as_ref().map(|s| s.version.clone()) else { return };
        // the video in its large view: it alone, under the title bar
        if self.video.as_ref().is_some_and(|v| v.large) {
            return self.paint_video_large(c, cx);
        }
        let new = self.screen_is_new();
        // un halo discret de l'accent derrière l'en-tête
        c.gradient_v(rect(0.0, m::TITLE_H, cx.w, 220.0), t.accent.fade(if t.dark { 0.13 } else { 0.10 }).over(t.bg), t.bg);
        let bottom = self.paint_bottom(c, cx);
        let x = PAD;
        let w = (cx.w - 2.0 * PAD).max(200.0);
        let y = m::TITLE_H + 16.0;
        self.logo(c, SUITE_LOGO, rect(x, y, 48.0, 48.0));
        // retour à la liste, à droite
        let bw = c.text_width(s.news_back, Font::BodyBold) + 32.0;
        self.button(c, rect(x + w - bw, y + 8.0, bw, 32.0), s.news_back, false, Some(Id::Back));
        let tw = w - 62.0 - bw - 16.0;
        let title = fill(if new { s.news_new } else { s.news_have }, &[("v", &version)]);
        // une fenêtre étroite : le titre en plus petit plutôt que coupé
        let font = if c.text_width(&title, Font::Hero) <= tw { Font::Hero } else { Font::Large };
        c.text(&title, rect(x + 62.0, y - 2.0, tw, 32.0), font, t.t1, Align::Left);
        let (sub, ink) = match &self.upd {
            Upd::Failed(e) if new => (fill(s.update_failed, &[("e", e)]), t.red),
            Upd::Done => (format!("{} · {}", s.news_done, s.updated), t.green),
            _ if new => (fill(s.news_new_sub, &[("v", plume_update::VERSION)]), t.t3),
            _ => (s.news_have_sub.to_string(), t.t3),
        };
        c.text(&sub, rect(x + 62.0, y + 28.0, tw, 20.0), Font::Body, ink, Align::Left);
        let top = y + HEAD_H;
        if self.paged() {
            return self.paint_page(c, cx, rect(0.0, top, cx.w, (cx.h - bottom - top).max(60.0)), x, w);
        }
        let list = self.news.as_ref().is_some_and(|n| n.manifest.is_some());
        let apps_h = if list { APPS_H } else { 0.0 };
        let area = rect(x, top, w, (cx.h - bottom - apps_h - top).max(60.0));
        if list {
            self.paint_items(c, cx, area);
            self.paint_apps(c, rect(x, area.bottom(), w, APPS_H));
        } else {
            self.paint_notes(c, area);
        }
        debug_assert!(ALL.len() == SUITE_LOGO);
    }
}
