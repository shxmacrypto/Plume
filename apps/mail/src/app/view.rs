//! Le dessin de la fenêtre : barre latérale (comptes et dossiers), liste des messages, message ouvert, menus, mots en bas.
//! Tout est redessiné à chaque image à partir de l'état ; les zones cliquables sont inscrites au passage. Les commandes
//! viennent du kit (`plume_ui::parts`).

use super::{
    App, Editing, Id, Lay, OLDER_H, Page, ROW_H, Reading,
    forms::{short_name, size_text},
    text_of, unquote, words,
};
use mail_core::{engine::Work, imap::Role, message};
use plume_ui::{
    Align, Btn, Canvas, Color, Font, PaintCx, Rect, St, Theme, dates, icons,
    icons::{Icon, Part},
    parts::{self, BTN_H, BTN_SMALL_H, CAPTION_W, FIELD_H, MenuItem, NAV_H, PAGE_PAD, Role as Kind, SIDEBAR_W, TITLE_H, Word, readable, word},
    rect,
};
use windows::Win32::{
    Foundation::{FILETIME, SYSTEMTIME},
    System::{
        SystemInformation::GetLocalTime,
        Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
    },
};
use windows::{
    Win32::Graphics::Imaging::{
        GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapPaletteTypeMedianCut,
        WICDecodeMetadataCacheOnLoad,
    },
    core::Interface,
};

const LOGO: &[u8] = include_bytes!("../../../../assets/brand/plume-mail-256.png");

/// Décode le logo intégré au programme en image prête pour Direct2D.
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

/// Un moment à l'heure d'ici.
struct Moment {
    y: u16,
    mo: u16,
    d: u16,
    h: u16,
    mi: u16,
    /// Le jour de la semaine (0 : lundi).
    wd: u32,
}

/// Un instant (secondes depuis 1970) à l'heure d'ici.
fn local(ts: i64) -> Option<Moment> {
    let ft = (ts.max(0) as u64 + 11_644_473_600) * 10_000_000;
    let f = FILETIME { dwLowDateTime: ft as u32, dwHighDateTime: (ft >> 32) as u32 };
    let (mut utc, mut here) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        FileTimeToSystemTime(&f, &mut utc).ok()?;
        if SystemTimeToTzSpecificLocalTime(None, &utc, &mut here).is_err() {
            here = utc;
        }
    }
    Some(Moment { y: here.wYear, mo: here.wMonth, d: here.wDay, h: here.wHour, mi: here.wMinute, wd: (here.wDayOfWeek as u32 + 6) % 7 })
}

/// Combien de jours séparent ce moment d'aujourd'hui (0 : aujourd'hui, 1 : hier ; None : à venir, ou une semaine et plus).
fn days_ago(ts: i64) -> Option<i64> {
    let (now, then) = (unsafe { GetLocalTime() }, local(ts)?);
    days_between((then.y, then.mo, then.d), (now.wYear, now.wMonth, now.wDay))
}

/// The same between two dates of here. (A day is not always 24 hours: twice a year, the clocks change.)
fn days_between(then: (u16, u16, u16), today: (u16, u16, u16)) -> Option<i64> {
    let day = |(y, m, d): (u16, u16, u16)| message::days_from_civil(y.into(), m.into(), d.into());
    Some(day(today) - day(then)).filter(|n| (0..7).contains(n))
}

/// La place d'un bouton rond au-dessus du message.
const STEP: f32 = 36.0;
/// La place du bouton qui montre ou cache un texte cité.
const QUOTE_H: f32 = 40.0;

const SAFE: Icon =
    Icon { name: "MAIL_SAFE", vb: 16.0, parts: &[Part::P("M8 2l4.8 1.8v3.8c0 3-2 5.2-4.8 6.4-2.8-1.2-4.8-3.4-4.8-6.4V3.8z"), Part::P("M6 8l1.4 1.4 2.8-2.8")] };
pub const WARN: Icon = Icon { name: "MAIL_WARN", vb: 16.0, parts: &[Part::P("M8 2.5 14.2 13.2H1.8z"), Part::P("M8 6.6v3M8 11.4v.1")] };
pub const MOVE: Icon = Icon {
    name: "MAIL_MOVE",
    vb: 16.0,
    parts: &[Part::P("M14 7V6a1.5 1.5 0 0 0-1.5-1.5H8L6.5 3h-3A1.5 1.5 0 0 0 2 4.5v7A1.5 1.5 0 0 0 3.5 13H7"), Part::P("M9 11h5.5M12.2 8.7l2.3 2.3-2.3 2.3")],
};
pub const LINK: Icon = Icon {
    name: "MAIL_LINK",
    vb: 16.0,
    parts: &[Part::P("M6.8 9.2a2.6 2.6 0 0 0 3.7 0l2-2a2.6 2.6 0 0 0-3.7-3.7l-.8.8"), Part::P("M9.2 6.8a2.6 2.6 0 0 0-3.7 0l-2 2a2.6 2.6 0 0 0 3.7 3.7l.8-.8")],
};

/// Le jaune d'une étoile, le même en clair et en sombre.
const STAR: Color = Color::hex(0xf5a50b);

/// Les couleurs douces des ronds d'initiales : toujours la même pour la même adresse.
const SOFT: [u32; 8] = [0xff6b6b, 0xf59e0b, 0x84a83a, 0x22b07d, 0x1fa3c4, 0x5b8def, 0x9a7bea, 0xe267b0];

/// La couleur d'une personne, d'après son adresse.
fn soft_color(address: &str) -> Color {
    let n = address.trim().to_lowercase().bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    Color::hex(SOFT[(n ^ (n >> 7)) as usize % SOFT.len()])
}

/// L'initiale d'une personne : la première lettre (ou le premier chiffre) de son nom.
fn initial(name: &str) -> String {
    name.chars().find(|c| c.is_alphanumeric()).map_or("?".to_string(), |c| c.to_uppercase().take(1).collect())
}

/// Le dessin d'un dossier d'après son rôle.
pub fn folder_icon(role: Role) -> &'static Icon {
    match role {
        Role::Inbox => &icons::INBOX,
        Role::Sent => &icons::SEND,
        Role::Drafts => &icons::FILE,
        Role::Trash => &icons::TRASH,
        Role::Junk => &icons::JUNK,
        Role::Archive | Role::All => &icons::ARCHIVE,
        Role::Other => &icons::FOLDER,
    }
}

/// Une phrase courte sans son point : le titre d'une page vide.
fn no_stop(text: &str) -> &str {
    text.trim_end_matches(['.', '。'])
}

impl App {
    /// La date d'un message. Dans la liste : l'heure pour aujourd'hui, « Hier », le jour de la semaine, le jour du mois
    /// pour cette année, la date entière avant. `long` : toujours la date et l'heure entières, en chiffres (citations).
    pub fn date_text(&self, ts: i64, long: bool) -> String {
        let Some(m) = local(ts).filter(|_| ts > 0) else { return String::new() };
        if long {
            return format!("{}-{:02}-{:02} {:02}:{:02}", m.y, m.mo, m.d, m.h, m.mi);
        }
        let l = self.dates();
        let now = unsafe { GetLocalTime() };
        match days_ago(ts) {
            Some(0) => format!("{:02}:{:02}", m.h, m.mi),
            Some(1) => self.s.yesterday.to_string(),
            Some(_) => dates::cap(dates::day(l, m.wd)),
            None if m.y == now.wYear => dates::day_month_short(l, m.d as u32, m.mo as u32),
            None => dates::date_short(l, m.d as u32, m.mo as u32, m.y as i64),
        }
    }

    /// La date entière d'un message ouvert, écrite comme on la dit : « Dimanche 20 décembre 2026, 11:05 ».
    fn full_date(&self, ts: i64) -> String {
        let Some(m) = local(ts).filter(|_| ts > 0) else { return String::new() };
        let l = self.dates();
        let day = match days_ago(ts) {
            Some(0) => dates::cap(dates::today(l)),
            Some(1) => dates::cap(dates::yesterday(l)),
            _ => dates::cap(&dates::long_date(l, m.wd, m.d as u32, m.mo as u32, Some(m.y as i64))),
        };
        format!("{day}, {:02}:{:02}", m.h, m.mi)
    }

    /// La langue des dates.
    fn dates(&self) -> plume_ui::lang::Lang {
        dates::lang(self.s.lang == super::i18n::Lang::Fr)
    }

    // ───────────────────────── petites pièces ─────────────────────────

    /// Où en est une commande, pour le kit.
    pub fn st(&self, id: Id) -> St {
        St::of(&id, self.hover.as_ref(), self.pressed.as_ref())
    }

    /// Un bouton du kit ; rien à cliquer quand il est éteint (`off`).
    pub fn button(&mut self, c: &mut Canvas, r: Rect, b: &Btn, off: bool, id: Id) {
        c.btn(r, b, self.st(id).off(off), &id);
        if !off {
            self.hits.add(r, id);
        }
    }

    /// Le rond d'une personne : son initiale sur une couleur douce.
    fn avatar(&self, c: &mut Canvas, r: Rect, name: &str, address: &str) {
        let t = &self.theme;
        let col = soft_color(if address.is_empty() { name } else { address });
        let base = if t.dark { Color::hex(0x242426) } else { Color::hex(0xffffff) };
        let fill = col.fade(if t.dark { 0.26 } else { 0.2 });
        c.fill_round(r, r.h / 2.0, fill);
        let font = if r.h >= 32.0 { Font::Title } else { Font::SmallBold };
        c.secret(|c| c.text(&initial(name), r, font, readable(col, fill.over(base)), Align::Center));
    }

    /// Une barre de défilement du kit, que l'on peut tirer.
    pub fn bar(&mut self, c: &mut Canvas, area: Rect, content: f32, top: f32, id: Id) {
        let mut st = self.st(id);
        st.down |= self.drag == Some(id);
        if let Some(r) = c.scroll_bar(area, content, top, st, &id) {
            self.hits.add(r, id);
        }
    }

    /// Le cadre d'un champ de saisie et ce qui y est écrit, quand le champ de Windows n'est pas posé dessus.
    #[allow(clippy::too_many_arguments)]
    pub fn field(&mut self, c: &mut Canvas, i: usize, r: Rect, name: &str, text: &str, hint: &str, masked: bool) {
        let t = self.theme.clone();
        let id = Id::Field(i);
        let lit = self.edit == Some(Editing::Field(i));
        c.field(r, name, lit, self.st(id), &id);
        if !lit && text.is_empty() {
            c.text(hint, text_of(r), Font::Body, t.t4, Align::Left);
        } else if !lit {
            let shown = if masked { "•".repeat(text.chars().count().min(40)) } else { text.lines().next().unwrap_or_default().to_string() };
            c.text(&shown, text_of(r), Font::Body, t.t1, Align::Left);
        }
        self.hits.add(r, id);
    }

    // ───────────────────────── la fenêtre ─────────────────────────

    pub fn paint_all(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        let t = self.theme.clone();
        c.skin(&t);
        self.hits.clear();
        c.clear(t.bg);
        let (w, h) = (cx.w, cx.h);
        let list_w = ((w - SIDEBAR_W) * 0.37).clamp(264.0, 380.0);
        let list = rect(SIDEBAR_W, 0.0, list_w, h);
        let search = rect(list.x + 12.0, 6.0, list.w - 24.0, FIELD_H);
        self.lay = Lay {
            w,
            h,
            nav: rect(0.0, 0.0, SIDEBAR_W, h),
            list,
            read: rect(list.right(), TITLE_H, (w - list.right()).max(0.0), h - TITLE_H),
            search_text: rect(search.x + 32.0, search.y + 1.0, search.w - 62.0, search.h - 2.0),
            list_max: 0.0,
            nav_max: 0.0,
        };
        self.paint_nav(c, &t, cx.active);
        match self.page {
            Page::Mail => {
                self.paint_list(c, &t, search);
                self.paint_actions(c, &t);
                self.paint_reading(c, &t);
            }
            Page::Settings => self.paint_settings(c, &t, rect(SIDEBAR_W, 0.0, w - SIDEBAR_W, h)),
        }
        let caption = self.paint_caption(c, cx);
        self.paint_sheet(c, &t);
        if self.sheet.is_some() {
            // la barre de titre reste libre sous une boîte de dialogue : déplacer, réduire, fermer
            for (r, id) in caption {
                self.hits.add(r, id);
            }
        }
        self.paint_menu(c);
        self.paint_toast(c);
        // le champ de saisie de Windows suit la place que cette image donne à sa case
        self.place_edit();
    }

    fn paint_caption(&mut self, c: &mut Canvas, cx: &PaintCx) -> Vec<(Rect, Id)> {
        let ids = [Id::Min, Id::Max, Id::Close];
        let hot = ids.iter().position(|id| self.hover == Some(*id) || self.pressed == Some(*id));
        let rects: Vec<(Rect, Id)> = c.window_buttons(cx.w, cx.maximized, cx.active, hot, &ids).into_iter().zip(ids).collect();
        for &(r, id) in &rects {
            self.hits.add(r, id);
        }
        rects
    }

    // ───────────────────────── la barre latérale ─────────────────────────

    fn paint_nav(&mut self, c: &mut Canvas, t: &Theme, active: bool) {
        let side = self.lay.nav;
        let s = self.s;
        c.sidebar(side.h);
        let wic = self.wic.clone();
        c.app_name(18.0, side.w - 30.0, "Plume Mail", active, 1, || png(&wic, LOGO));
        // écrire : ce que l'on vient faire le plus souvent ici
        let new = Btn::new(s.new_message).icon(&icons::PENCIL).primary();
        self.button(c, rect(12.0, TITLE_H + 8.0, side.w - 24.0, 36.0), &new, self.boxes.is_empty(), Id::New);
        // en bas : les réglages, et la version plus récente de la suite quand il y en a une
        let gear = rect(10.0, side.h - NAV_H - 14.0, side.w - 20.0, NAV_H);
        let mut bottom = gear.y - 8.0;
        let update = self.update.clone().map(|v| {
            let r = rect(12.0, bottom - BTN_H, side.w - 24.0, BTN_H);
            bottom = r.y - 8.0;
            (r, s.update_to.replace("{v}", &v))
        });
        // entre les deux : les comptes et leurs dossiers, qui défilent quand ils sont trop nombreux
        let top = TITLE_H + 56.0;
        let nav = rect(0.0, top, side.w - 1.0, (bottom - top).max(0.0));
        self.lay.nav = nav;
        const HEAD: f32 = 34.0;
        const ROW: f32 = NAV_H - 2.0;
        let total = self.boxes.iter().map(|mb| HEAD + mb.folders.len() as f32 * ROW + 12.0).sum::<f32>() + NAV_H + 6.0;
        self.lay.nav_max = (total - nav.h).max(0.0);
        self.nav_scroll = self.nav_scroll.clamp(0.0, self.lay.nav_max);
        c.clip(nav);
        let mut y = nav.y - c.snap(self.nav_scroll);
        for b in 0..self.boxes.len() {
            // le compte est un titre, pas un dossier : son initiale, son adresse ; un clic ouvre sa boîte de réception
            let r = rect(10.0, y, side.w - 20.0, HEAD);
            let (email, error) = (self.boxes[b].account.email.clone(), self.boxes[b].error.clone());
            let hot = matches!(self.hover, Some(Id::Account(k) | Id::AccountMore(k)) if k == b);
            self.avatar(c, rect(r.x + 8.0, r.y + 7.0, 20.0, 20.0), &email, &email);
            let room = r.w - 36.0 - if hot || error.is_some() { 30.0 } else { 6.0 };
            c.secret(|c| c.text(&email, rect(r.x + 36.0, r.y, room, r.h), Font::SmallBold, if hot { t.t1 } else { t.t2 }, Align::Left));
            c.note(r, Kind::Tab, &email, self.st(Id::Account(b)), &Id::Account(b));
            self.hits.add(r.intersect(&nav), Id::Account(b));
            let end = rect(r.right() - 30.0, r.y + 3.0, 28.0, 28.0);
            if hot {
                c.btn(end, &Btn::round(&icons::MORE, word(Word::More)), self.st(Id::AccountMore(b)), &Id::AccountMore(b));
                self.hits.add(end.intersect(&nav), Id::AccountMore(b));
            } else if let Some(why) = error {
                let text = words::trouble(s, &why, self.kind_of(b));
                c.fill_round(end.centered(8.0, 8.0), 4.0, t.red);
                c.tip(end, &text, &("error", b));
            }
            y += HEAD;
            for f in 0..self.boxes[b].folders.len() {
                let mb = &self.boxes[b];
                let folder = mb.folders[f].clone();
                let current = self.page == Page::Mail && self.cur.as_ref().is_some_and(|(cb, raw)| *cb == b && *raw == folder.raw);
                // le nombre de non-lus, là où il veut dire quelque chose
                let unread = if matches!(folder.role, Role::Drafts | Role::Sent | Role::Trash) { 0 } else { mb.unread.get(&folder.raw).copied().unwrap_or(0) };
                let count = if unread > 0 { unread.to_string() } else { String::new() };
                let x = 10.0 + (folder.depth as f32 * 14.0).min(56.0);
                let r = rect(x, y, side.w - 10.0 - x, ROW);
                let label = self.folder_label(&folder);
                if folder.no_select {
                    // un dossier qui ne contient que d'autres dossiers
                    c.icon(&icons::FOLDER, rect(r.x + 14.0, r.y + (r.h - 17.0) / 2.0, 17.0, 17.0), t.t4);
                    c.text(&label, rect(r.x + 42.0, r.y, r.w - 54.0, r.h), Font::Body, t.t3, Align::Left);
                } else {
                    let id = Id::Folder(b, f);
                    c.nav(r, folder_icon(folder.role), &label, &count, self.st(id).on(current), &id);
                    self.hits.add(r.intersect(&nav), id);
                }
                y += ROW;
            }
            y += 12.0;
        }
        let r = rect(10.0, y, side.w - 20.0, NAV_H);
        c.nav(r, &icons::PLUS, s.add_account, "", self.st(Id::AddAccount), &Id::AddAccount);
        self.hits.add(r.intersect(&nav), Id::AddAccount);
        c.unclip();
        self.bar(c, nav, total, self.nav_scroll, Id::NavBar);
        if let Some((r, label)) = update {
            self.button(c, r, &Btn::new(&label).icon(&icons::UP), false, Id::Update);
        }
        c.nav(gear, &icons::GEAR, word(Word::Settings), "", self.st(Id::Settings).on(self.page == Page::Settings), &Id::Settings);
        self.hits.add(gear, Id::Settings);
    }

    // ───────────────────────── la liste ─────────────────────────

    fn paint_list(&mut self, c: &mut Canvas, t: &Theme, search: Rect) {
        let col = self.lay.list;
        let s = self.s;
        let Some((b, raw)) = self.cur.clone().filter(|(b, _)| *b < self.boxes.len()) else {
            self.lay.list = Rect::default();
            return;
        };
        c.vline(col.right() - 1.0, 0.0, col.h, t.sep);
        // ── chercher
        let lit = self.edit == Some(Editing::Search);
        c.field(search, s.search, lit, self.st(Id::Search), &Id::Search);
        c.icon(&icons::SEARCH, rect(search.x + 10.0, search.y + 9.0, 16.0, 16.0), t.t3);
        if !lit {
            let (text, ink) = if self.filter.is_empty() { (s.search, t.t3) } else { (self.filter.as_str(), t.t1) };
            c.text(text, self.lay.search_text, Font::Body, ink, Align::Left);
        }
        self.hits.add(search, Id::Search);
        if !self.filter.is_empty() {
            self.button(c, rect(search.right() - 31.0, search.y + 3.0, 28.0, 28.0), &Btn::round(&icons::CLOSE, word(Word::Clear)), false, Id::SearchClear);
        }
        // ── le dossier : son nom, combien de messages ou ce que fait le compte, et de quoi relever le courrier
        let mb = &self.boxes[b];
        let folder = mb.folders.iter().find(|f| f.raw == raw);
        let title = folder.map_or(raw.clone(), |f| self.folder_label(f));
        let role = folder.map_or(Role::Other, |f| f.role);
        let (work, error) = (mb.work, mb.error.clone());
        let unread = mb.unread.get(&raw).copied().unwrap_or(0);
        let (x, w) = (col.x + 20.0, col.w - 40.0);
        c.page_title(x, TITLE_H + 2.0, w - 28.0, &title, "");
        let hint = self.hint_of(Id::Sync);
        self.button(c, rect(col.right() - 12.0 - BTN_H, TITLE_H + 3.0, BTN_H, BTN_H), &Btn::round(&icons::RELOAD, &hint), false, Id::Sync);
        let line = match work {
            Work::Connecting => s.connecting.to_string(),
            Work::Syncing => s.syncing.to_string(),
            Work::Sending => s.sending.to_string(),
            Work::Searching => s.searching.to_string(),
            Work::Idle | Work::Reading if unread > 0 => format!("{}  ·  {}", s.count(self.shown.len(), s.message), s.count(unread, s.unread)),
            Work::Idle | Work::Reading => s.count(self.shown.len(), s.message),
        };
        c.text(&line, rect(x, TITLE_H + 34.0, w, 20.0), Font::Small, t.t3, Align::Left);
        let mut top = TITLE_H + 64.0;
        // ── ce qui ne va pas, en entier, au-dessus des messages : un clic mène aux réglages du compte
        if let Some(why) = error.filter(|_| work == Work::Idle) {
            let text = words::trouble(s, &why, self.kind_of(b));
            let tw = col.w - 24.0 - 52.0;
            let th = c.text_height(&text, tw, Font::Small);
            let r = rect(col.x + 12.0, top, col.w - 24.0, th + 44.0);
            let ink = readable(t.red, t.bg);
            c.fill_round(r, parts::CARD_R, t.red.fade(if self.hover == Some(Id::StatusError) { 0.2 } else { 0.13 }));
            c.icon(&WARN, rect(r.x + 14.0, r.y + 11.0, 16.0, 16.0), ink);
            c.text_block(&text, rect(r.x + 40.0, r.y + 11.0, tw, th), Font::Small, t.t1);
            c.text(s.account_edit_title, rect(r.x + 40.0, r.bottom() - 28.0, tw, 18.0), Font::SmallBold, ink, Align::Left);
            c.note(r, Kind::Button, s.fix, self.st(Id::StatusError), &Id::StatusError);
            self.hits.add(r, Id::StatusError);
            top = r.bottom() + 10.0;
        }
        let list = rect(col.x, top, col.w - 1.0, (col.h - top).max(0.0));
        self.lay.list = list;
        self.hits.add(list, Id::List);
        if self.shown.is_empty() {
            let (icon, text) = if self.filter.trim().is_empty() { (folder_icon(role), s.no_messages) } else { (&icons::SEARCH, s.no_match) };
            // (rien à dire tant que la première relève n'a pas répondu)
            if !self.messages.is_empty() || !matches!(work, Work::Connecting | Work::Syncing) {
                c.empty(rect(list.x + 20.0, list.y, list.w - 40.0, list.h), icon, "", no_stop(text));
            }
            return;
        }
        // (a search asks the server about every message, listed or not)
        let more = self.older > 0 && self.filter.trim().is_empty();
        let rows_h = self.shown.len() as f32 * ROW_H;
        let total = rows_h + if more { OLDER_H } else { 8.0 };
        self.lay.list_max = (total - list.h).max(0.0);
        self.list_scroll = self.list_scroll.clamp(0.0, self.lay.list_max);
        let scroll = c.snap(self.list_scroll);
        let place = (self.boxes[b].account.id.clone(), raw);
        c.clip(list);
        let first = (scroll / ROW_H).floor() as usize;
        let last = (((scroll + list.h) / ROW_H).ceil() as usize).min(self.shown.len());
        // la liste est un seul arrêt de Tab : le message choisi, sinon le premier que l'on voit
        let stop = (first..last).find(|&row| self.sel == Some(self.messages[self.shown[row]].uid)).unwrap_or(first);
        let outgoing = matches!(role, Role::Sent | Role::Drafts);
        for row in first..last {
            let r = rect(list.x + 8.0, list.y + row as f32 * ROW_H - scroll, list.w - 16.0, ROW_H - 2.0);
            self.paint_row(c, t, row, r, outgoing, row == stop, &place);
        }
        let y = list.y + rows_h - scroll;
        if more && y < list.bottom() {
            let b = Btn::new(if self.older_asked { s.loading } else { words::older(s) });
            let bw = c.btn_w(&b).min(list.w - 24.0);
            let r = rect(list.x + ((list.w - bw) / 2.0).round(), y + (OLDER_H - BTN_H) / 2.0, bw, BTN_H);
            c.btn(r, &b, self.st(Id::Older).off(self.older_asked), &Id::Older);
            if !self.older_asked {
                self.hits.add(r.intersect(&list), Id::Older);
            }
        }
        c.unclip();
        self.bar(c, list, total, self.list_scroll, Id::ListBar);
    }

    /// Un message de la liste : qui (son initiale), quand, l'objet, les premiers mots s'ils sont connus.
    #[allow(clippy::too_many_arguments)]
    fn paint_row(&mut self, c: &mut Canvas, t: &Theme, row: usize, r: Rect, outgoing: bool, stop: bool, place: &(String, String)) {
        let s = self.s;
        let list = self.lay.list;
        let msg = &self.messages[self.shown[row]];
        let info = self.rows.get(row).cloned().unwrap_or_default();
        let selected = if self.picked.is_empty() { self.sel == Some(msg.uid) } else { self.picked.contains(&msg.uid) };
        // une conversation fermée montre le non-lu de tous ses messages
        let closed = info.count > 1 && !self.open_threads.contains(&info.key);
        let unread = if closed { info.unread } else { !msg.flags.seen };
        // dans « Envoyés » et « Brouillons », la personne qui compte est le destinataire
        let (who, address) = if outgoing {
            let people = message::people_in(&msg.to);
            let names: Vec<&str> = people.iter().map(|(n, a)| if n.is_empty() { a.as_str() } else { n.as_str() }).collect();
            (if names.is_empty() { format!("{} …", s.to) } else { names.join(", ") }, people.first().map(|p| p.1.clone()).unwrap_or_default())
        } else {
            (if msg.from_name.is_empty() { msg.from.clone() } else { msg.from_name.clone() }, msg.from.clone())
        };
        let subject = if msg.subject.is_empty() { s.no_subject.to_string() } else { msg.subject.clone() };
        let preview = self.previews.get(place).and_then(|p| p.get(&msg.uid)).filter(|p| p.0 == msg.date).map(|p| p.1.clone()).unwrap_or_default();
        let (flagged, attached, date) = (msg.flags.flagged, msg.attachments, self.date_text(msg.date, false));
        let mut name = format!("{who}, {subject}, {date}");
        if unread {
            name.push_str(&format!(", {}", s.unread.0));
        }
        c.list_row(r, &name, self.st(Id::Row(row)).on(selected), stop, &Id::Row(row));
        self.hits.add(r.intersect(&list), Id::Row(row));
        let hot = matches!(self.hover, Some(Id::Row(k) | Id::RowFlag(k) | Id::ThreadToggle(k)) if k == row);
        // les messages plus anciens d'une conversation ouverte, en retrait sous elle
        let indent = if info.child { 20.0 } else { 0.0 };
        if info.child {
            c.vline(r.x + 30.0, r.y - 2.0, r.h + 2.0, t.sep);
        }
        if unread {
            c.fill_round(rect(r.x + 3.0 + indent, r.y + (r.h - 8.0) / 2.0, 8.0, 8.0), 4.0, t.accent);
        }
        let d = if info.child { 28.0 } else { 36.0 };
        self.avatar(c, rect(r.x + 14.0 + indent, r.y + (r.h - d) / 2.0, d, d), &who, &address);
        let x = r.x + 14.0 + indent + d + 11.0;
        let right = r.right() - 10.0;
        // deux lignes, ou trois quand les premiers mots sont connus
        let y = r.y + if preview.is_empty() { 14.0 } else { 5.0 };
        let dw = c.text_width(&date, if unread { Font::SmallBold } else { Font::Small }).ceil() + 2.0;
        let accent = readable(t.accent, t.bg);
        c.secret(|c| {
            c.text(&date, rect(right - dw, y, dw, 20.0), if unread { Font::SmallBold } else { Font::Small }, if unread { accent } else { t.t3 }, Align::Right);
        });
        let mut end = right - dw - 8.0;
        // le nombre de messages de la conversation : un clic l'ouvre ou la ferme (au clavier : flèches droite et gauche)
        if info.count > 1 && !info.child {
            let label = info.count.to_string();
            let pw = c.text_width(&label, Font::SmallBold).ceil() + 14.0;
            let pill = rect(end - pw, y + 1.0, pw, 18.0);
            c.fill_round(pill, 9.0, if self.hover == Some(Id::ThreadToggle(row)) { t.fill2 } else { t.fill });
            c.secret(|c| c.text(&label, pill, Font::SmallBold, if closed { t.t2 } else { accent }, Align::Center));
            c.tip(pill, &s.count(info.count, s.message), &Id::ThreadToggle(row));
            self.hits.add(pill.inset(-3.0).intersect(&list), Id::ThreadToggle(row));
            end = pill.x - 6.0;
        }
        c.secret(|c| {
            let bold = if unread { Font::BodyBold } else { Font::Body };
            c.text(&who, rect(x, y, (end - x).max(10.0), 20.0), bold, t.t1, Align::Left);
            // l'étoile et le trombone, au bout de la deuxième ligne
            let mut end = if flagged || hot { right - 20.0 } else { right };
            if attached {
                c.icon(&icons::CLIP, rect(end - 14.0, y + 23.0, 14.0, 14.0), t.t3);
                end -= 20.0;
            }
            c.text(&subject, rect(x, y + 20.0, (end - x - 4.0).max(10.0), 20.0), bold, if unread { t.t1 } else { t.t2 }, Align::Left);
            c.text(&preview, rect(x, y + 39.0, (right - x).max(10.0), 18.0), Font::Small, t.t3, Align::Left);
        });
        if flagged || hot {
            let star = rect(right - 16.0, y + 22.0, 16.0, 16.0);
            if flagged {
                c.icon_fill(&icons::STAR, star, STAR);
            } else {
                c.icon(&icons::STAR, star, if self.hover == Some(Id::RowFlag(row)) { STAR } else { t.t3 });
            }
            c.tip(star.inset(-4.0), if flagged { s.unflag } else { s.flag }, &Id::RowFlag(row));
            self.hits.add(star.inset(-4.0).intersect(&list), Id::RowFlag(row));
        }
    }

    // ───────────────────────── le message ouvert ─────────────────────────

    /// Ce que l'on fait du message choisi : au-dessus de lui, dans la barre de titre. Ce qui ne tient pas reste dans « … ».
    fn paint_actions(&mut self, c: &mut Canvas, t: &Theme) {
        let left = self.lay.read.x + 16.0;
        let Some(flags) = self.flags_of(&self.targets()) else { return };
        let s = self.s;
        let open = self.reading.as_ref().is_some_and(|r| r.message.is_some());
        let room = self.lay.w - 3.0 * CAPTION_W - 12.0 - left;
        let reply = Btn::new(s.reply).icon(&icons::REPLY);
        let reply_w = c.btn_w(&reply);
        let named = room >= reply_w + 5.0 * STEP;
        let base = if named { reply_w + 6.0 } else { STEP };
        // du plus utile au moins utile : ce qui dépasse s'en va par la fin
        let mut wanted = vec![Id::Delete, Id::ReplyAll, Id::Forward, Id::Archive, Id::Flag, Id::Unread, Id::MoveTo];
        if self.archive_of().is_none() {
            wanted.retain(|id| *id != Id::Archive);
        }
        // (le « … » a toujours sa place, les traits de séparation prennent la leur)
        wanted.truncate(((room - base - STEP - 20.0) / STEP).floor().max(0.0) as usize);
        let y = (TITLE_H - BTN_H) / 2.0 + 1.0;
        if named {
            self.button(c, rect(left, y, reply_w, BTN_H), &reply, !open, Id::Reply);
        } else {
            let hint = self.hint_of(Id::Reply);
            self.button(c, rect(left, y, BTN_H, BTN_H), &Btn::round(&icons::REPLY, &hint), !open, Id::Reply);
        }
        let mut x = left + base;
        let groups: [&[(Id, &Icon)]; 3] = [
            &[(Id::ReplyAll, &icons::REPLY_ALL), (Id::Forward, &icons::MAIL_FORWARD)],
            &[(Id::Archive, &icons::ARCHIVE), (Id::MoveTo, &MOVE), (Id::Delete, &icons::TRASH)],
            &[(Id::Unread, &icons::MAIL), (Id::Flag, &icons::STAR)],
        ];
        for (g, group) in groups.into_iter().enumerate() {
            if g > 0 && group.iter().any(|(id, _)| wanted.contains(id)) {
                c.vline(x + 3.0, y + 8.0, BTN_H - 16.0, t.sep);
                x += 10.0;
            }
            for &(id, icon) in group.iter().filter(|(id, _)| wanted.contains(id)) {
                let off = matches!(id, Id::ReplyAll | Id::Forward) && !open;
                let r = rect(x, y, BTN_H, BTN_H);
                let hint = self.hint_of(id);
                self.button(c, r, &Btn::round(icon, &hint), off, id);
                if id == Id::Flag && flags.flagged {
                    // un message suivi : l'étoile se remplit
                    c.icon_fill(&icons::STAR, r.centered(16.0, 16.0), STAR);
                }
                x += STEP;
            }
        }
        self.button(c, rect(x, y, BTN_H, BTN_H), &Btn::round(&icons::MORE, word(Word::More)), false, Id::More);
    }

    fn paint_reading(&mut self, c: &mut Canvas, t: &Theme) {
        let area = self.lay.read;
        let s = self.s;
        if self.no_accounts {
            let all = rect(SIDEBAR_W, TITLE_H, self.lay.w - SIDEBAR_W, area.h);
            c.empty(all, &WARN, "", no_stop(words::accounts_unread(s)));
            return;
        }
        if self.boxes.is_empty() {
            // premier lancement : une seule chose à faire (la boîte du compte ouverte la dit déjà)
            if self.sheet.is_some() {
                return;
            }
            let all = rect(SIDEBAR_W, TITLE_H, self.lay.w - SIDEBAR_W, area.h);
            let y = c.empty(all, &icons::MAIL, s.welcome, s.welcome_text);
            let add = Btn::new(s.add_account).icon(&icons::PLUS).primary();
            let bw = c.btn_w(&add);
            self.button(c, rect(all.x + ((all.w - bw) / 2.0).round(), y, bw, BTN_H), &add, false, Id::AddAccountHere);
            return;
        }
        if area.w < 80.0 {
            return;
        }
        self.hits.add(area, Id::Reading);
        if !self.picked.is_empty() {
            c.empty(area.inset_xy(20.0, 0.0), &icons::MAIL, &s.count(self.picked.len(), s.message), no_stop(words::picked_hint(s)));
            return;
        }
        let Some(mut r) = self.reading.take() else {
            c.empty(area.inset_xy(20.0, 0.0), &icons::MAIL, "", no_stop(s.pick_message));
            return;
        };
        // un brouillon se reprend pour être fini et envoyé
        let draft = self.boxes.get(r.account).is_some_and(|mb| mb.folders.iter().any(|f| f.raw == r.folder && f.role == Role::Drafts));
        self.paint_message(c, t, &mut r, draft);
        self.reading = Some(r);
    }

    fn paint_message(&mut self, c: &mut Canvas, t: &Theme, r: &mut Reading, draft: bool) {
        let (area, s) = (self.lay.read, self.s);
        let Some(msg) = r.message.as_ref() else {
            c.text(s.loading, rect(area.x, area.y + area.h * 0.34, area.w, 22.0), Font::Body, t.t3, Align::Center);
            return;
        };
        // une ligne se lit bien jusqu'à une centaine de caractères : la colonne ne s'élargit pas au-delà
        let width = (area.w - 2.0 * PAGE_PAD).clamp(60.0, 680.0);
        let x = area.x + PAGE_PAD;
        // la hauteur de chaque paragraphe ne se recalcule que si la largeur change
        if r.laid_for != width {
            r.heights = r
                .paragraphs
                .iter()
                .map(|p| {
                    let (depth, text) = unquote(p);
                    c.text_height(text, width - quote_dx(depth), Font::Body)
                })
                .collect();
            r.laid_for = width;
        }
        let sum = &msg.summary;
        let subject = if sum.subject.is_empty() { s.no_subject } else { sum.subject.as_str() };
        let subject_h = c.text_height(subject, width, Font::Large);
        let files_h = self.files_height(c, msg, width);
        let head_h = 14.0 + subject_h + 16.0 + 44.0 + 14.0 + files_h + 16.0;
        let folded: f32 = r.quotes.iter().filter(|q| !q.open).map(|q| r.heights[q.from..q.to].iter().sum::<f32>()).sum();
        let body_h = r.heights.iter().sum::<f32>() - folded + r.quotes.len() as f32 * QUOTE_H;
        let foot_h = if r.cut { 30.0 } else { 0.0 } + 26.0 + BTN_SMALL_H + 28.0;
        r.max_scroll = (head_h + body_h + foot_h - area.h).max(0.0);
        r.scroll = r.scroll.clamp(0.0, r.max_scroll);
        c.clip(area);
        let mut y = area.y + 14.0 - c.snap(r.scroll);
        c.text_block(subject, rect(x, y, width, subject_h), Font::Large, t.t1);
        y += subject_h + 16.0;
        self.paint_people(c, t, msg, rect(x, y, width, 44.0));
        y += 44.0 + 14.0;
        if files_h > 0.0 {
            self.paint_files(c, t, msg, rect(x, y, width, files_h));
            y += files_h;
        }
        c.hline(x, y, width, t.sep);
        y += 16.0;
        // ── le texte : seuls les paragraphes visibles sont dessinés ; ce qui est cité se replie derrière un bouton
        let mut k = 0;
        while k < r.paragraphs.len() {
            if let Some((i, q)) = r.quotes.iter().enumerate().find(|(_, q)| q.from == k) {
                let id = Id::Quote(i);
                let b = Btn::new(if q.open { words::hide_quote(s) } else { words::show_quote(s) }).icon(if q.open { &icons::UP } else { &icons::MORE });
                let br = rect(x, y + 6.0, c.btn_w(&b), BTN_SMALL_H);
                if br.bottom() > area.y && br.y < area.bottom() {
                    c.btn(br, &b, self.st(id), &id);
                    self.hits.add(br.intersect(&area), id);
                }
                y += QUOTE_H;
                if !q.open {
                    k = q.to;
                    continue;
                }
            }
            let height = r.heights[k];
            if y + height >= area.y && y <= area.bottom() {
                let (depth, text) = unquote(&r.paragraphs[k]);
                for d in 0..depth.min(4) {
                    c.fill(rect(x + 2.0 + d as f32 * 14.0, y, 2.0, height), t.fill2);
                }
                let dx = quote_dx(depth);
                c.text_block(text, rect(x + dx, y, width - dx, height), Font::Body, if depth > 0 { t.t2 } else { t.t1 });
            }
            y += height;
            k += 1;
        }
        if r.cut {
            c.text(s.cut_note, rect(x, y + 8.0, width, 18.0), Font::Small, t.t3, Align::Left);
            y += 30.0;
        }
        y += 26.0;
        self.paint_foot(c, t, msg, rect(x, y, width, BTN_SMALL_H), draft, r.links.len());
        c.unclip();
        self.bar(c, area, area.h + r.max_scroll, r.scroll, Id::ReadBar);
    }

    /// Qui a écrit, à qui, quand.
    fn paint_people(&mut self, c: &mut Canvas, t: &Theme, msg: &message::Parsed, r: Rect) {
        let (s, sum) = (self.s, &msg.summary);
        let name = if sum.from_name.is_empty() { sum.from.as_str() } else { sum.from_name.as_str() };
        self.avatar(c, rect(r.x, r.y + 2.0, 40.0, 40.0), name, &sum.from);
        let x = r.x + 52.0;
        let when = self.full_date(sum.date);
        let when_w = c.text_width(&when, Font::Small).ceil() + 4.0;
        // (la date passe à la deuxième ligne quand la colonne est étroite)
        let side = when_w < r.w * 0.45;
        let line = r.right() - x - if side { when_w + 12.0 } else { 0.0 };
        let nw = c.text_width(name, Font::BodyBold).ceil().min(line);
        c.text(name, rect(x, r.y + 1.0, nw + 2.0, 22.0), Font::BodyBold, t.t1, Align::Left);
        // l'adresse se voit toujours : un nom peut en cacher une autre
        if !sum.from_name.is_empty() && line - nw > 50.0 {
            c.text(&sum.from, rect(x + nw + 8.0, r.y + 1.0, line - nw - 8.0, 22.0), Font::Small, t.t3, Align::Left);
        }
        let few = |list: &str| list.chars().take(300).collect::<String>();
        let mut to = format!("{} {}", s.to, few(&sum.to));
        if !msg.cc.is_empty() {
            to.push_str(&format!("   {} {}", s.cc, few(&msg.cc)));
        }
        if side {
            c.text(&when, rect(r.right() - when_w, r.y + 1.0, when_w, 22.0), Font::Small, t.t3, Align::Right);
        } else {
            to = format!("{when}  ·  {to}");
        }
        let second = rect(x, r.y + 22.0, r.right() - x, 20.0);
        c.text(&to, second, Font::Small, t.t3, Align::Left);
        if c.text_width(&to, Font::Small) > second.w {
            c.tip(second, &to, &"to");
        }
    }

    /// Sous le texte : reprendre un brouillon, les liens, copier ; et comment le message est affiché.
    fn paint_foot(&mut self, c: &mut Canvas, t: &Theme, msg: &message::Parsed, r: Rect, draft: bool, links: usize) {
        let s = self.s;
        let label = format!("{} ({links})", s.links);
        let mut buttons: Vec<(Id, Btn)> = vec![];
        if draft {
            buttons.push((Id::EditDraft, Btn::new(s.edit_draft).icon(&icons::PENCIL).primary()));
        }
        if links > 0 {
            buttons.push((Id::Links, Btn::new(&label).icon(&LINK)));
        }
        buttons.push((Id::CopyText, Btn::new(s.copy_text).icon(&icons::COPY)));
        let mut x = r.x;
        for (id, b) in buttons {
            let br = rect(x, r.y, c.btn_w(&b), r.h);
            c.btn(br, &b, self.st(id), &id);
            self.hits.add(br.intersect(&self.lay.read), id);
            x = br.right() + 8.0;
        }
        if msg.from_html {
            // un message en page web est affiché en texte : dit une fois, sans prendre de place
            let label = words::as_text(s);
            let w = c.text_width(label, Font::Small).ceil() + 24.0;
            if x + 8.0 + w <= r.right() {
                let r = rect(x + 8.0, r.y, w, r.h);
                c.icon(&SAFE, rect(r.x, r.y + 6.0, 16.0, 16.0), t.t3);
                c.text(label, rect(r.x + 22.0, r.y, w - 20.0, r.h), Font::Small, t.t3, Align::Left);
                c.tip(r, s.from_html, &"as text");
            }
        }
    }

    /// La largeur d'une carte de pièce jointe.
    fn file_w(&self, c: &mut Canvas, a: &message::Attachment, width: f32) -> f32 {
        let name = c.text_width(&short_name(&a.name, 40), Font::BodyBold).max(c.text_width(&size_text(a.size), Font::Small));
        (name.ceil() + 62.0).min(width)
    }

    /// La hauteur que prennent les pièces jointes : autant de rangées qu'il en faut.
    fn files_height(&self, c: &mut Canvas, msg: &message::Parsed, width: f32) -> f32 {
        if msg.attachments.is_empty() {
            return 0.0;
        }
        let (mut rows, mut x) = (1, 0.0);
        for a in &msg.attachments {
            let w = self.file_w(c, a, width);
            if x > 0.0 && x + w > width {
                rows += 1;
                x = 0.0;
            }
            x += w + 8.0;
        }
        rows as f32 * 52.0 + 8.0
    }

    /// Les pièces jointes : un clic les enregistre.
    fn paint_files(&mut self, c: &mut Canvas, t: &Theme, msg: &message::Parsed, r: Rect) {
        let area = self.lay.read;
        let (mut x, mut y) = (r.x, r.y);
        for (i, a) in msg.attachments.iter().enumerate() {
            // la vraie extension, la dernière, se voit toujours : un nom trop long perd son milieu
            let name = short_name(&a.name, 40);
            let w = self.file_w(c, a, r.w);
            if x > r.x && x + w > r.right() {
                (x, y) = (r.x, y + 52.0);
            }
            let runs = message::can_run(&a.name);
            let ink = if runs { readable(t.orange, t.bg) } else { t.t1 };
            let card = rect(x, y, w, 44.0);
            let id = Id::Attachment(i);
            c.fill_round(card, 12.0, if self.hover == Some(id) { t.fill2 } else { t.fill });
            c.icon(if runs { &WARN } else { &icons::CLIP }, rect(card.x + 14.0, card.y + 13.0, 18.0, 18.0), if runs { ink } else { t.t2 });
            c.secret(|c| {
                c.text(&name, rect(card.x + 44.0, card.y + 4.0, w - 52.0, 20.0), Font::BodyBold, ink, Align::Left);
                c.text(&size_text(a.size), rect(card.x + 44.0, card.y + 22.0, w - 52.0, 18.0), Font::Small, t.t3, Align::Left);
            });
            c.note_tip(card, Kind::Button, &format!("{} · {}", self.s.save_title, a.name), self.st(id), &id);
            self.hits.add(card.intersect(&area), id);
            x += w + 8.0;
        }
    }

    // ───────────────────────── menus, mots en bas ─────────────────────────

    fn paint_menu(&mut self, c: &mut Canvas) {
        let Some(menu) = self.menu.as_ref() else { return };
        // un clic ailleurs le ferme
        self.hits.add(rect(0.0, 0.0, self.lay.w, self.lay.h), Id::MenuDim);
        let items: Vec<MenuItem> =
            menu.items.iter().map(|i| MenuItem { icon: i.icon, keys: i.keys, ticked: i.ticked, danger: i.danger, ..MenuItem::new(&i.label) }).collect();
        let ids: Vec<Id> = (0..items.len()).map(Id::Menu).collect();
        let hot = ids.iter().position(|id| self.hover == Some(*id)).or(menu.at_key);
        for (r, id) in c.menu(menu.at, (self.lay.w, self.lay.h), &items, hot, &ids).into_iter().zip(ids) {
            if r.w > 0.0 {
                self.hits.add(r, id);
            }
        }
    }

    fn paint_toast(&mut self, c: &mut Canvas) {
        let (w, h) = (self.lay.w, self.lay.h);
        // un message qui va partir : le temps de changer d'avis passe avant tout autre mot
        if self.pending() {
            let (r, act) = c.toast_act(w, h, Some(&icons::SEND), self.s.sending, words::undo(self.s), self.st(Id::UndoSend), &Id::Toast, &Id::UndoSend);
            self.hits.add(r, Id::Toast);
            self.hits.add(act, Id::UndoSend);
            return;
        }
        // messages just taken out of the folder: the same, unless something newer is said
        if let Some(text) = self.undoable().filter(|_| self.toast.is_none()).map(|l| l.text.clone()) {
            let (r, act) = c.toast_act(w, h, None, &text, words::undo(self.s), self.st(Id::UndoMove), &Id::Toast, &Id::UndoMove);
            self.hits.add(r, Id::Toast);
            self.hits.add(act, Id::UndoMove);
            return;
        }
        let Some((text, _)) = self.toast.as_ref() else { return };
        let r = c.toast(w, h, None, text, &Id::Toast);
        self.hits.add(r, Id::Toast);
    }
}

/// Le retrait d'un texte cité `depth` fois.
fn quote_dx(depth: usize) -> f32 {
    depth.min(4) as f32 * 14.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_keep_their_color_and_letter() {
        assert_eq!(soft_color("Ann@Example.com"), soft_color(" ann@example.com"));
        // plusieurs personnes : pas toutes de la même couleur
        let names = ["ann", "bob", "carl", "dana", "eve", "fred"];
        let seen: std::collections::HashSet<String> = names.iter().map(|n| format!("{:?}", soft_color(&format!("{n}@example.com")))).collect();
        assert!(seen.len() >= 3, "{seen:?}");
        assert_eq!((initial("élan"), initial("\"Bob\""), initial("4 seasons"), initial("…")), ("É".into(), "B".into(), "4".into(), "?".into()));
    }

    #[test]
    fn moments_know_their_day() {
        // le 10 novembre 2026 à midi (temps universel) est un mardi partout entre -11 et +11 heures
        let m = local(1_794_312_000).unwrap();
        assert_eq!((m.y, m.mo, m.d, m.wd), (2026, 11, 10, 1));
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
        assert_eq!(days_ago(now), Some(0));
        assert_eq!(days_ago(now - 40 * 86_400), None);
        // the clocks of France changed on 28 March 2027; the end of a year; a week and more, and the future
        for (then, today, days) in [
            ((2027, 3, 27), (2027, 3, 28), Some(1)),
            ((2027, 3, 27), (2027, 3, 29), Some(2)),
            ((2026, 12, 31), (2027, 1, 1), Some(1)),
            ((2027, 1, 1), (2027, 1, 7), Some(6)),
            ((2027, 1, 1), (2027, 1, 8), None),
            ((2027, 1, 2), (2027, 1, 1), None),
        ] {
            assert_eq!(days_between(then, today), days, "{then:?} {today:?}");
        }
    }
}
