//! The Apps page. The installed apps as small tiles in four groups (a press opens the app; its menu, from the dots or a
//! right click, holds the rest: card_menu.rs), then the apps that are not installed, with what each one does and its
//! Install, then a closed section: the apps that get no more updates (`apps::RETIRED`). Above, one card, only when there is something to do ([`Hub::notices`]). The field at the top right finds an
//! app while typing: a letter typed anywhere starts it, Enter opens the first tile, Esc clears it.
//!
//! Installs wait for each other ([`Hub::queue`]): several can be asked for in a row, or all of them at once.

use crate::{
    apps::{self, ALL, App},
    i18n::fill,
    pages::tr,
    stale,
    tools::{self, Fetch},
    ui::{Hub, Id, Upd},
    versions,
};
use plume_ui::{
    Align, Btn, Canvas, Color, Cx, EditStyle, Event, Font, PaintCx, Rect, Tone, icons,
    icons::Icon,
    parts::{self, PAGE_PAD, TITLE_H, Word, word},
    rect,
};

/// The groups of the page: their name and their apps (indexes of [`ALL`]). With `apps::RETIRED` after them:
/// `apps::SHOWN`.
pub const GROUPS: [(&str, &[usize]); 4] =
    [("Every day", &[0, 2, 6, 7, 12]), ("Files", &[1, 5, 15, 11]), ("Sound and pictures", &[4, 20, 21, 17, 18]), ("The PC", &[3, 10, 19])];

const TILE_H: f32 = 64.0;
const GAP: f32 = 10.0;
/// A tile is never narrower: as many side by side as fit, up to four.
const TILE_MIN: f32 = 200.0;
const FIND_W: f32 = 220.0;

/// What an app is, in two or three words, under its name.
pub fn what(app: App) -> &'static str {
    match app {
        App::Web => tr("Web browser"),
        App::Fex => tr("File explorer"),
        App::Mail => tr("All your mail"),
        App::Viewer => tr("This PC from a phone"),
        App::Music => tr("Music and lyrics"),
        App::Drop => tr("Send to your phone"),
        App::Launcher => tr("Find and open anything"),
        App::Passwords => tr("Encrypted vault"),
        App::Media => tr("Photos and videos"),
        App::Task => tr("What slows the PC"),
        App::Clean => tr("Free up space"),
        App::Backup => tr("Automatic backups"),
        App::Clipboard => tr("Clipboard history"),
        App::Pdf => tr("Read, sign, merge"),
        App::Calendar => tr("Agenda and reminders"),
        App::Convert => tr("Change file formats"),
        App::Notepad => tr("Notes and sticky pads"),
        App::Cut => tr("Video editing"),
        App::Create => tr("Photo editing, design"),
        App::Boost => tr("A faster Windows"),
        App::Snap => tr("Screenshots and video"),
        App::Replay => tr("Clips of your games"),
    }
}

/// "Music": the name in a tile, where every app is one of Plume's.
fn short(app: App) -> &'static str {
    app.name().strip_prefix("Plume ").unwrap_or(app.name())
}

/// A text as it is compared: small letters, without accents.
fn plain(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'â' | 'ä' | 'á' | 'ã' | 'å' | 'ą' => 'a',
            'ç' | 'ć' => 'c',
            'é' | 'è' | 'ê' | 'ë' | 'ę' => 'e',
            'î' | 'ï' | 'í' | 'ì' | 'ı' => 'i',
            'ł' => 'l',
            'ñ' | 'ń' => 'n',
            'ô' | 'ö' | 'ó' | 'ò' | 'õ' => 'o',
            'ş' | 'ś' => 's',
            'ù' | 'û' | 'ü' | 'ú' => 'u',
            'ź' | 'ż' => 'z',
            c => c,
        })
        .collect()
}

/// How well an app answers what is typed: 0 its name starts with it, 1 a word of its name or of what it is does,
/// 2 it is somewhere in its words; None: not at all. `texts`: the name, what it is, what it does.
fn rank(typed: &str, texts: [&str; 3]) -> Option<u8> {
    let q = plain(typed.trim());
    let [name, what, does] = texts.map(plain);
    let starts = |t: &str| t.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(&q));
    if name.starts_with(&q) || name.strip_prefix("plume ").is_some_and(|n| n.starts_with(&q)) {
        Some(0)
    } else if starts(&name) || starts(&what) {
        Some(1)
    } else if q.chars().count() >= 2 && [&name, &what, &does].iter().any(|t| t.contains(&q)) {
        Some(2)
    } else {
        None
    }
}

/// How many tiles side by side in `w`.
fn columns(w: f32) -> usize {
    (((w + GAP) / (TILE_MIN + GAP)).floor() as usize).clamp(1, 4)
}

/// Something to do or to know, above the apps: a line of the one card at the top.
pub struct Notice {
    pub icon: &'static Icon,
    /// An app's logo rather than the icon.
    pub logo: Option<usize>,
    pub ink: Color,
    pub title: String,
    pub sub: String,
    /// Label, main one, place (None: not now).
    pub buttons: Vec<(String, bool, Option<Id>)>,
    pub progress: Option<f32>,
}

impl Hub {
    /// What there is to do: the update of everything, updates that need no download, apps to restart, tools still
    /// coming or missing.
    pub fn notices(&self) -> Vec<Notice> {
        use crate::frame::ic;
        let (t, s) = (&self.theme, self.s);
        let blank = Notice { icon: &ic::UPDATE, logo: None, ink: t.accent, title: String::new(), sub: String::new(), buttons: vec![], progress: None };
        let mut out = Vec::new();
        let free = !self.installing();
        let v = |v: &str| v.trim_start_matches('v').to_string();
        match &self.upd {
            Upd::Available(tag) => out.push(Notice {
                title: fill(s.available, &[("v", &v(tag))]),
                sub: self.release_line().unwrap_or_else(|| s.available_sub.into()),
                buttons: vec![(s.whats_new.into(), false, Some(Id::WhatsNew)), (s.update_all.into(), true, free.then_some(Id::Update))],
                ..blank
            }),
            Upd::Downloading(tag, p) => out.push(Notice {
                title: fill(s.downloading, &[("v", &v(tag)), ("p", &p.to_string())]),
                sub: s.available_sub.into(),
                progress: Some(*p as f32 / 100.0),
                ..blank
            }),
            Upd::Installing => out.push(Notice { title: s.updating.into(), sub: s.available_sub.into(), ..blank }),
            Upd::Done => out.push(Notice {
                icon: &ic::DONE,
                ink: t.green,
                title: fill(s.up_to_date, &[("v", plume_update::SUITE_VERSION)]),
                // (what was not updated has its own line below)
                sub: self.updated_words().or(self.not_updated_words().map(|_| String::new())).unwrap_or_else(|| s.updated.into()),
                ..blank
            }),
            Upd::Failed(e) => out.push(Notice {
                icon: &ic::WARN,
                ink: t.red,
                title: fill(s.update_failed, &[("e", e)]),
                buttons: vec![(s.retry.into(), true, free.then_some(Id::Update))],
                ..blank
            }),
            _ => {
                // apps the kept installer has a newer version of (one of them was updated alone before)
                // (those of an update to finish have their own line below)
                let list = self.kept_offers();
                if !list.is_empty() && !self.outcome_can_finish() {
                    let named: Vec<(App, String)> = list.iter().map(|(i, v)| (ALL[*i], v.clone())).collect();
                    out.push(Notice {
                        title: fill(tr("New versions: {apps}. Open apps take theirs when you restart them."), &[("apps", &versions::list_line(&named))]),
                        buttons: vec![(s.update_all.into(), true, free.then_some(Id::UpdateKept))],
                        ..blank
                    });
                }
            }
        }
        let blank = || Notice { icon: &icons::RELOAD, logo: None, ink: t.accent, title: String::new(), sub: String::new(), buttons: vec![], progress: None };
        self.outcome_notices(&mut out);
        let (still, by_hand) = self.stale.groups();
        if !still.is_empty() {
            let busy = self.stale.busy;
            let label = stale::button_label(still.len(), busy, tr);
            out.push(Notice { title: stale::still_line(&still, tr), buttons: vec![(label.into(), true, (!busy).then_some(Id::Stale))], ..blank() });
        }
        if !by_hand.is_empty() {
            out.push(Notice { title: stale::by_hand_line(&by_hand, tr), ..blank() });
        }
        for (i, f) in self.fetches.iter().enumerate() {
            // (an app just installed says it on its own card, where the person is looking)
            let Some(f) = f.as_ref().filter(|_| self.installed[i] && !self.fresh[i]) else { continue };
            let Some(line) = tools::line(ALL[i], f, self.borrowed_percent(i), tr) else { continue };
            out.push(Notice {
                logo: Some(i),
                title: line,
                buttons: self.tools_button(i).map(|l| (l.to_string(), false, Some(Id::Tools(i)))).into_iter().collect(),
                progress: self.tools_progress(i),
                ..blank()
            });
        }
        out
    }

    /// "Updated: Music 1.9.0 → 1.10.0": what the last update changed.
    fn updated_words(&self) -> Option<String> {
        let line = self.outcome.as_ref().map(|o| o.updated_line()).filter(|l| !l.is_empty())?;
        Some(fill(tr("Updated: {apps}."), &[("apps", &line)]))
    }

    /// "Not updated: Cut (another program is using it).": the apps the last update could not write.
    pub fn not_updated_words(&self) -> Option<String> {
        let line = self.outcome.as_ref().filter(|o| o.finished).map(|o| o.failed_line()).filter(|l| !l.is_empty())?;
        Some(fill(tr("Not updated: {apps}."), &[("apps", &line)]))
    }

    /// Under "You now have Plume Suite 2.0.0", right after an update; false: an app kept its version.
    pub fn done_words(&self) -> (String, bool) {
        match self.not_updated_words() {
            Some(words) => (words, false),
            None => (format!("{} · {}", self.s.news_done, self.s.updated), true),
        }
    }

    /// The lines of the last installation (outcome.rs): what it updated, what it could not, or that it was cut.
    fn outcome_notices(&self, out: &mut Vec<Notice>) {
        use crate::frame::ic;
        let Some(o) = &self.outcome else { return };
        let t = &self.theme;
        let line = |icon, ink, title: String, sub: &str, buttons| Notice { icon, logo: None, ink, title, sub: sub.into(), buttons, progress: None };
        let close = (tr("Close").to_string(), false, Some(Id::OutcomeClose));
        let free = !self.installing();
        // (after an update, the first line says it)
        if let Some(words) = self.updated_words().filter(|_| self.upd != Upd::Done) {
            // (one Close for the whole result, on its last line)
            let last = o.finished && o.failed_line().is_empty() && !self.finishing;
            out.push(line(&ic::DONE, t.green, words, "", if last { vec![close.clone()] } else { vec![] }));
        }
        if self.finishing {
            out.push(line(&ic::UPDATE, t.accent, self.s.updating.into(), "", vec![]));
        } else if !o.finished {
            let sub = tr("Your apps still work. Finishing it gives each one its new version, without a download.");
            out.push(line(
                &ic::WARN,
                t.orange,
                tr("The last update was interrupted.").into(),
                sub,
                vec![close, (tr("Finish the update").into(), true, free.then_some(Id::Finish))],
            ));
        } else if let Some(title) = self.not_updated_words() {
            let sub = tr("They keep the version they had, and still work.");
            out.push(line(&ic::WARN, t.orange, title, sub, vec![close, (self.s.retry.into(), true, free.then_some(Id::Finish))]));
        }
    }

    /// "Try again", or "Download" on a metered connection: what the app's missing tools offer.
    fn tools_button(&self, i: usize) -> Option<&'static str> {
        match &self.fetches[i] {
            Some(Fetch::Failed { .. }) => Some(self.s.retry),
            Some(Fetch::Metered { .. }) => Some(tr("Download")),
            _ => None,
        }
    }

    fn tools_progress(&self, i: usize) -> Option<f32> {
        match &self.fetches[i] {
            Some(Fetch::Getting { percent, .. }) => percent.or(self.borrowed_percent(i)).map(|p| p.min(100) as f32 / 100.0),
            _ => None,
        }
    }

    /// The apps that answer the search, best first.
    fn found(&self) -> Vec<usize> {
        let mut v: Vec<(u8, usize)> = Vec::new();
        for &i in &apps::SHOWN {
            if let Some(r) = rank(&self.query, [ALL[i].name(), what(ALL[i]), self.s.desc[i]]) {
                v.push((r, i));
            }
        }
        v.sort_by_key(|x| x.0);
        v.into_iter().map(|x| x.1).collect()
    }

    fn searching(&self) -> bool {
        !self.query.trim().is_empty()
    }

    /// The app is shown among those to install: it is not installed, or was installed there a moment ago (it stays
    /// where the person pressed Install, with Open, until the page shows again).
    fn to_install(&self, i: usize) -> bool {
        !self.installed[i] || self.fresh[i]
    }

    /// The first installed app of the search: what Enter opens.
    fn first_found(&self) -> Option<usize> {
        self.found().into_iter().find(|&i| self.installed[i])
    }

    // ───────────────────────── search ─────────────────────────

    /// Starts typing in the search field, after `first` when it was a letter typed in the page.
    pub fn find_start(&mut self, first: Option<char>) {
        if let Some(ch) = first {
            self.query.push(ch);
            self.scroll = 0.0;
        }
        self.finding = true;
    }

    pub fn find_clear(&mut self) {
        self.query.clear();
        self.finding = false;
        self.scroll = 0.0;
    }

    /// The real text field of Windows over the drawn one, while the person types; away under a menu or a dialog.
    pub fn place_find(&mut self) {
        let free = self.tab == crate::ui::Tab::Apps && self.screen.is_none() && self.welcome.is_none() && !self.covered();
        match self.find_rect.filter(|_| self.finding && free) {
            Some(r) => {
                let inner = rect(r.x + 34.0, r.y + 7.0, r.w - 66.0, r.h - 14.0);
                if self.find_shown {
                    self.win.edit_place(inner);
                } else {
                    let t = &self.theme;
                    let end = self.query.encode_utf16().count();
                    let st = EditStyle {
                        fg: t.t1,
                        bg: t.fill.over(t.bg),
                        size: 13.0,
                        select: Some((end, end)),
                        placeholder: tr("Find an app").into(),
                        password: false,
                        multiline: false,
                    };
                    self.win.edit_show(inner, &self.query, &st);
                    self.win.edit_focus();
                    self.find_shown = true;
                }
            }
            None if self.find_shown => {
                self.win.edit_hide();
                self.find_shown = false;
                // (typing goes on where it was once the menu or the dialog closes, but not on another page)
                self.finding = self.finding && self.covered();
            }
            None => {}
        }
    }

    /// The events of the search. True: taken.
    pub fn find_event(&mut self, ev: &Event, cx: &mut Cx) -> bool {
        if self.tab != crate::ui::Tab::Apps || self.covered() {
            return false;
        }
        match ev {
            Event::EditChanged(q) if self.find_shown => {
                self.query = q.clone();
                self.scroll = 0.0;
            }
            Event::EditKey { vk: 0x0D, .. } if self.find_shown => {
                if let Some(i) = self.first_found().filter(|_| self.searching()) {
                    self.act(Id::Open(i), cx);
                }
            }
            Event::EditKey { vk: 0x1B, .. } if self.find_shown => {
                self.find_clear();
                self.win.edit_set_text("");
            }
            Event::EditBlur if self.find_shown => {
                self.finding = false;
            }
            Event::Key { vk: 0x1B, .. } if !self.query.is_empty() => self.find_clear(),
            // Ctrl+F, as everywhere
            Event::Key { vk: 0x46, mods, .. } if mods.ctrl => self.find_start(None),
            Event::Char(ch) if ch.is_alphanumeric() => self.find_start(Some(*ch)),
            _ => return false,
        }
        cx.repaint();
        true
    }

    fn paint_find(&mut self, c: &mut Canvas, r: Rect) {
        let t = self.theme.clone();
        let hint = tr("Find an app");
        c.field(r, hint, self.finding, self.st(&Id::Find), &Id::Find);
        c.icon(&icons::SEARCH, rect(r.x + 11.0, r.y + (r.h - 15.0) / 2.0, 15.0, 15.0), t.t3);
        self.hits.add(r, Id::Find);
        if !self.finding || self.covered() {
            let (words, ink) = if self.query.is_empty() { (hint, t.t3) } else { (self.query.as_str(), t.t1) };
            c.secret(|c| c.text(words, rect(r.x + 35.0, r.y, r.w - 66.0, r.h), Font::Body, ink, Align::Left));
        }
        if !self.query.is_empty() {
            let b = Btn::round(&icons::CLOSE, word(Word::Clear));
            self.btn(c, rect(r.right() - 30.0, r.y + (r.h - 24.0) / 2.0, 24.0, 24.0), &b, Some(Id::FindClear));
        }
        self.find_rect = Some(r);
    }

    // ───────────────────────── the page ─────────────────────────

    pub fn paint_list(&mut self, c: &mut Canvas, cx: &PaintCx, page: Rect) {
        let (x, cw) = (page.x + PAGE_PAD, (page.w - 2.0 * PAGE_PAD).clamp(200.0, 1240.0));
        // the title, and the search on its right (under it in a narrow window)
        let s = self.s;
        let beside = cw >= 480.0;
        let sub = if self.installed.iter().any(|&b| b) { "" } else { s.sub_none };
        let mut top = c.page_title(x, TITLE_H, if beside { cw - FIND_W - 20.0 } else { cw }, s.welcome, sub);
        if beside {
            self.paint_find(c, rect(x + cw - FIND_W, TITLE_H + 1.0, FIND_W, parts::FIELD_H));
        } else {
            self.paint_find(c, rect(x, top - 4.0, cw, parts::FIELD_H));
            top += parts::FIELD_H + 8.0;
        }
        self.view = rect(page.x, top, page.w, (page.h - top).max(0.0));
        self.clamp_scroll();
        self.scrolled = true;
        c.clip(self.view);
        let y0 = top - self.scroll;
        // (a little room for what rises above its line)
        let mut y = y0 + 4.0;
        let looking = self.searching();
        if !looking {
            y = self.paint_notices(c, x, y, cw);
        }
        let cols = columns(cw);
        let found = if looking { self.found() } else { apps::SHOWN.to_vec() };
        // (a search shows them all: what the person types says what they want)
        let (gone, found): (Vec<usize>, Vec<usize>) = found.into_iter().partition(|&i| !looking && ALL[i].retired());
        let mine: Vec<usize> = found.iter().copied().filter(|&i| !self.to_install(i)).collect();
        let others: Vec<usize> = found.iter().copied().filter(|&i| self.to_install(i)).collect();
        if looking {
            let first = self.first_found();
            y = self.paint_tiles(c, &mine, (x, y, cw), cols, y0, first);
        } else if mine.len() < 8 {
            // a few apps: groups of one or two would only spread them
            y = self.paint_tiles(c, &mine, (x, y, cw), cols, y0, None);
        } else {
            for (name, list) in GROUPS {
                let list: Vec<usize> = list.iter().copied().filter(|i| mine.contains(i)).collect();
                if !list.is_empty() {
                    y = c.group_title(x, y, cw, tr(name));
                    y = self.paint_tiles(c, &list, (x, y, cw), cols, y0, None);
                }
            }
        }
        if !others.is_empty() {
            y = self.paint_others(c, &others, (x, y, cw), y0, looking);
        }
        if !gone.is_empty() {
            y = self.paint_retired(c, &gone, (x, y, cw), cols, y0);
        }
        if found.is_empty() {
            let area = rect(x, y, cw, (self.view.bottom() - y).clamp(220.0, 420.0));
            y = c.empty(area, &icons::SEARCH, tr("No app matches"), tr("Try another word: what the app does works too.")) + 20.0;
        }
        self.scrolled = false;
        c.unclip();
        self.content_h = y + 4.0 - y0;
        self.paint_scrollbar(c);
        let _ = cx;
    }

    /// The card at the top: a line per thing to do. Returns where the page goes on.
    fn paint_notices(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let list = self.notices();
        if list.is_empty() {
            return y;
        }
        let t = self.theme.clone();
        let tx = x + 18.0 + 24.0 + 14.0;
        // each line: its words, then its buttons beside them, or under them when the words would be squeezed
        struct Line {
            h: f32,
            words: f32,
            title: f32,
            under: bool,
            buttons: Vec<f32>,
        }
        let lines: Vec<Line> = list
            .iter()
            .map(|n| {
                let buttons: Vec<f32> = n.buttons.iter().map(|b| c.btn_w(&Btn::new(&b.0))).collect();
                let bw = buttons.iter().map(|w| w + 8.0).sum::<f32>();
                let full = x + w - 18.0 - tx;
                let under = bw > 0.0 && full - bw - 12.0 < 260.0;
                let words = if under { full } else { full - bw - if bw > 0.0 { 12.0 } else { 0.0 } };
                let title = c.text_height(&n.title, words, Font::BodyBold);
                let sub = if n.sub.is_empty() { 0.0 } else { 3.0 + c.text_height(&n.sub, words, Font::Small) };
                let bar = if n.progress.is_some() { 12.0 } else { 0.0 };
                let h = (14.0 + title + sub + bar + 14.0).max(60.0) + if under { parts::BTN_H + 10.0 } else { 0.0 };
                Line { h, words, title, under, buttons }
            })
            .collect();
        let card = rect(x, y, w, lines.iter().map(|l| l.h).sum());
        c.card(card);
        c.fill_round(card, parts::CARD_R, t.accent.fade(if t.dark { 0.10 } else { 0.07 }));
        c.stroke_round(card, parts::CARD_R, t.accent.fade(0.4), 1.0);
        let mut ly = y;
        for (k, (n, l)) in list.iter().zip(&lines).enumerate() {
            if k > 0 {
                c.hline(tx, ly, x + w - 18.0 - tx, t.sep);
            }
            let words_h = l.h - if l.under { parts::BTN_H + 10.0 } else { 0.0 };
            let sub_h = if n.sub.is_empty() { 0.0 } else { c.text_height(&n.sub, l.words, Font::Small) };
            let bar = if n.progress.is_some() { 12.0 } else { 0.0 };
            let used = l.title + if sub_h > 0.0 { 3.0 + sub_h } else { 0.0 } + bar;
            let wy = ly + (words_h - used) / 2.0;
            let sign = rect(x + 18.0, ly + (words_h - 24.0) / 2.0, 24.0, 24.0);
            match n.logo {
                Some(i) => self.logo(c, i, sign),
                None => c.icon(n.icon, sign.inset(1.0), n.ink),
            }
            c.text_block(&n.title, rect(tx, wy, l.words, l.title), Font::BodyBold, t.t1);
            if sub_h > 0.0 {
                c.text_block(&n.sub, rect(tx, wy + l.title + 3.0, l.words, sub_h), Font::Small, t.t2);
            }
            if let Some(p) = n.progress {
                c.progress(rect(tx, wy + used - 5.0, l.words, 5.0), p, &("notice", k));
            }
            let by = if l.under { ly + words_h - 4.0 } else { ly + (l.h - parts::BTN_H) / 2.0 };
            let mut bx = if l.under { tx } else { x + w - 18.0 - l.buttons.iter().sum::<f32>() - 8.0 * l.buttons.len().saturating_sub(1) as f32 };
            for ((label, main, id), bw) in n.buttons.iter().zip(&l.buttons) {
                self.button(c, rect(bx, by, *bw, parts::BTN_H), label, *main, *id);
                bx += bw + 8.0;
            }
            ly += l.h;
        }
        card.bottom() + 22.0
    }

    /// Tiles side by side; `first`: the one Enter opens. Returns where the page goes on.
    fn paint_tiles(&mut self, c: &mut Canvas, list: &[usize], (x, y, w): (f32, f32, f32), cols: usize, y0: f32, first: Option<usize>) -> f32 {
        if list.is_empty() {
            return y;
        }
        let tw = (w - GAP * (cols - 1) as f32) / cols as f32;
        for (n, &i) in list.iter().enumerate() {
            let r = rect(x + (n % cols) as f32 * (tw + GAP), y + (n / cols) as f32 * (TILE_H + GAP), tw, TILE_H);
            self.cards[i] = (r.y - y0, r.bottom() - y0);
            self.paint_tile(c, i, r, first == Some(i));
        }
        y + list.len().div_ceil(cols) as f32 * (TILE_H + GAP) - GAP + 22.0
    }

    /// The apps that get no more updates: a heading that opens and closes them, then a sentence, the installed ones as
    /// tiles, and the others with their Install. Closed, nothing of them is on the page.
    fn paint_retired(&mut self, c: &mut Canvas, list: &[usize], (x, y, w): (f32, f32, f32), cols: usize, y0: f32) -> f32 {
        let t = self.theme.clone();
        let title = tr("No longer updated");
        let id = Id::Retired;
        let b = Btn::new(title).icon(if self.retired_open { &icons::CHEVRON_DOWN } else { &icons::CHEVRON_RIGHT }).tone(Tone::Ghost);
        let r = rect(x - 8.0, y - 5.0, c.btn_w(&b), parts::BTN_H);
        c.btn(r, &b, self.st(&id), &id);
        self.place(r, id);
        let mut y = r.bottom() + 8.0;
        if !self.retired_open {
            // (their place, for who brings one of them into view: the heading)
            for &i in list {
                self.cards[i] = (r.y - y0, r.bottom() - y0);
            }
            return y + 8.0;
        }
        let words = tr("These apps get no more updates. The ones you have keep working, with everything you saved in them.");
        let h = c.text_height(words, w, Font::Small);
        c.text_block(words, rect(x, y, w, h), Font::Small, t.t2);
        y += h + 14.0;
        let (mine, others): (Vec<usize>, Vec<usize>) = list.iter().copied().partition(|&i| !self.to_install(i));
        y = self.paint_tiles(c, &mine, (x, y, w), cols, y0, None);
        if !others.is_empty() {
            // (as in a search: no heading, no "Install all")
            y = self.paint_others(c, &others, (x, y, w), y0, true);
        }
        y
    }

    /// The pointer is on something of the app `i`.
    fn over(&self, i: usize) -> bool {
        matches!(self.hover, Some(Id::Install(k) | Id::Tools(k) | Id::Open(k) | Id::More(k) | Id::AppUpdate(k)) if k == i)
    }

    /// An installed app: its logo, its name, what it is (or what it needs). A press opens it.
    fn paint_tile(&mut self, c: &mut Canvas, i: usize, r: Rect, first: bool) {
        let t = self.theme.clone();
        let s = self.s;
        let app = ALL[i];
        let leaving = matches!(self.busy, Some((k, false)) if k == i);
        let id = Id::Open(i);
        let mut st = self.st(&id).on(first).off(leaving);
        st.hot = self.over(i);
        c.card_pick(r, app.name(), st, &id);
        if !leaving {
            self.place(r, id);
        }
        // what it does, for who stays on it
        let broken = app.broken_why(s);
        let mut more = s.desc[i].to_string();
        if let Some(why) = broken {
            more = format!("{more}\n{}: {why}", s.broken);
        }
        if app.retired() {
            more = format!("{more}\n{}", tr("No longer updated"));
        }
        if let Some(line) = self.fetches[i].as_ref().and_then(|f| tools::line(app, f, self.borrowed_percent(i), tr)) {
            more = line;
        }
        c.tip(r, &more, &("about", i));
        self.logo(c, i, rect(r.x + 12.0, r.y + (r.h - 38.0) / 2.0, 38.0, 38.0));
        let x = r.x + 60.0;
        let w = r.right() - 12.0 - x;
        c.text(short(app), rect(x, r.y + 11.0, w - 26.0, 21.0), Font::Title, t.t1, Align::Left);
        let line = rect(x, r.y + 33.0, w, 18.0);
        let quiet = |c: &mut Canvas, words: &str, ink: Color| c.text(words, line, Font::Small, ink, Align::Left);
        let offer = self.app_offer(i);
        let read = |col: Color| parts::readable(col, if t.dark { Color::hex(0x2c2c2e) } else { Color::hex(0xffffff) });
        if leaving {
            quiet(c, s.removing, t.t3);
        } else if self.defaulting == Some(i) {
            quiet(c, s.opening, t.t3);
        } else if self.versions.updating == Some(i) {
            quiet(c, tr("Updating…"), read(t.accent));
        } else if let Some(Fetch::Getting { tool, .. }) = &self.fetches[i] {
            let p = self.tools_progress(i);
            let words = match p {
                Some(p) => fill(tr("Getting {tool}… {p} %"), &[("tool", tools::shown(tool)), ("p", &format!("{:.0}", p * 100.0))]),
                None => fill(tr("Getting {tool}…"), &[("tool", tools::shown(tool))]),
            };
            quiet(c, &words, read(t.accent));
            if let Some(p) = p {
                c.progress(rect(r.x + 14.0, r.bottom() - 6.0, r.w - 28.0, 3.0), p, &("tile", i));
            }
        } else if let Some(Fetch::Failed { tools: missing, .. } | Fetch::Metered { tools: missing, .. }) = &self.fetches[i] {
            quiet(c, &fill(tr("{tools}: not downloaded yet."), &[("tools", &tools::names(missing))]), read(t.orange));
        } else if let Some(o) = offer {
            // its update: that app alone
            let b = Btn::new(tr("Update"));
            let bw = (c.btn_w(&b) - 10.0).min(w);
            let ready = self.offer_ready(&o);
            self.btn(c, rect(x - 2.0, r.y + 33.0, bw, 22.0), &b, ready.then_some(Id::AppUpdate(i)));
            c.text(&o.version, rect(x + bw + 6.0, r.y + 33.0, (w - bw - 6.0).max(0.0), 22.0), Font::Small, t.t3, Align::Left);
        } else if broken.is_some() {
            quiet(c, s.broken, read(t.red));
        } else {
            quiet(c, what(app), t.t3);
        }
        self.paint_dots(c, i, rect(r.right() - 34.0, r.y + 7.0, 28.0, 28.0));
    }

    /// The three dots: the menu of the app `i`.
    fn paint_dots(&mut self, c: &mut Canvas, i: usize, r: Rect) {
        let id = Id::More(i);
        let name = format!("{} · {}", ALL[i].name(), word(Word::More));
        c.btn(r, &Btn::round(&icons::MORE, &name), self.st(&id).on(self.menu == Some(i)), &id);
        self.place(r, id);
        if self.menu == Some(i) && self.menu_at.is_none() {
            self.menu_anchor = r;
        }
    }

    /// The apps that can be added, two side by side when there is room: what each one does, and Install.
    fn paint_others(&mut self, c: &mut Canvas, list: &[usize], (x, y, w): (f32, f32, f32), y0: f32, looking: bool) -> f32 {
        let (t, s) = (self.theme.clone(), self.s);
        let mut y = y;
        // (nothing installed yet: the page's title says it all)
        let some = self.installed.iter().any(|&b| b);
        let ready = self.can_install_all();
        if !looking {
            let label = tr("Install all");
            let bw = c.btn_w(&Btn::new(label));
            if some || ready.len() > 1 {
                let title = if some { s.not_installed } else { tr("Apps") };
                let next = c.group_title(x, y, w - bw - 10.0, title);
                if ready.len() > 1 {
                    let id = (!matches!(self.upd, Upd::Downloading(..) | Upd::Installing)).then_some(Id::InstallAll);
                    self.btn(c, rect(x + w - bw, y - 3.0, bw, parts::BTN_SMALL_H), &Btn::new(label), id);
                }
                y = next;
            }
        }
        let cols = if w >= 680.0 { 2 } else { 1 };
        let cw = (w - GAP * (cols - 1) as f32) / cols as f32;
        for pair in list.chunks(cols) {
            let heights: Vec<f32> = pair.iter().map(|&i| self.other_words(c, i, cw).2).collect();
            let h = heights.iter().fold(0.0f32, |a, b| a.max(*b));
            for (k, &i) in pair.iter().enumerate() {
                let r = rect(x + k as f32 * (cw + GAP), y, cw, h);
                self.cards[i] = (r.y - y0, r.bottom() - y0);
                self.paint_other(c, i, r, &t);
            }
            y += h + GAP;
        }
        y - GAP + 22.0
    }

    /// The words of an app to install: what it does, what does not work yet, and the height its card wants in `w`.
    fn other_words(&mut self, c: &mut Canvas, i: usize, w: f32) -> (String, String, f32, f32) {
        let s = self.s;
        let app = ALL[i];
        let needs: Vec<&str> = app.needs().iter().filter(|n| !self.installed[**n as usize]).map(|n| n.name()).collect();
        let mut does = s.desc[i].to_string();
        if !self.installed[i] && !needs.is_empty() {
            does = format!("{does} {}", fill(s.installs_too, &[("apps", &needs.join(", "))]));
        }
        // just installed, its tools being fetched: said instead of what it does
        let fetch = self.fetches[i].clone().filter(|_| self.installed[i]);
        if let Some(line) = fetch.as_ref().and_then(|f| tools::line(app, f, self.borrowed_percent(i), tr)) {
            does = line;
        }
        let why = app.broken_why(s).filter(|_| app.available()).unwrap_or("").to_string();
        let buttons = self.other_buttons(c, i).iter().map(|b| b.1 + 8.0).sum::<f32>() + if self.installed[i] { 36.0 } else { 0.0 };
        let tw = (w - 14.0 - 40.0 - 14.0 - buttons - 14.0).max(90.0);
        let mut h = 13.0 + 21.0 + 2.0 + c.text_height(&does, tw, Font::Small) + 13.0;
        if !why.is_empty() {
            h += 2.0 + c.text_height(&why, tw, Font::Small);
        }
        if self.installed[i] && self.tools_button(i).is_some() {
            h += 10.0 + parts::BTN_SMALL_H;
        }
        (does, why, h.max(68.0), tw)
    }

    /// The buttons at the right of an app to install: label, width, main one, place.
    fn other_buttons(&self, c: &mut Canvas, i: usize) -> Vec<(&'static str, f32, bool, Option<Id>)> {
        let s = self.s;
        let app = ALL[i];
        let updating = matches!(self.upd, Upd::Downloading(..) | Upd::Installing);
        let list = if matches!(self.busy, Some((k, _)) if k == i) {
            vec![(if self.installed[i] { s.removing } else { s.installing }, false, None)]
        } else if self.installed[i] {
            // (its tools' own button goes under the words that ask the question: `paint_other`)
            vec![(s.open, true, Some(Id::Open(i)))]
        } else if !app.available() {
            vec![]
        } else if self.queue.contains(&i) {
            // its turn comes; pressed again: no longer
            vec![(tr("Waiting…"), false, Some(Id::Install(i)))]
        } else {
            // (an update or a repair runs: no install then; another install: this one waits for it)
            let ready = !updating && (!self.installing() || self.installs());
            vec![(s.install, false, ready.then_some(Id::Install(i)))]
        };
        list.into_iter().map(|(l, main, id)| (l, c.btn_w(&Btn::new(l)), main, id)).collect()
    }

    fn paint_other(&mut self, c: &mut Canvas, i: usize, r: Rect, t: &plume_ui::Theme) {
        let s = self.s;
        let app = ALL[i];
        let (does, why, _, tw) = self.other_words(c, i, r.w);
        c.card(r);
        self.logo(c, i, rect(r.x + 14.0, r.y + 14.0, 40.0, 40.0));
        let x = r.x + 68.0;
        let nw = c.text_width(short(app), Font::Title).ceil() + 2.0;
        c.text(short(app), rect(x, r.y + 13.0, nw.min(tw), 21.0), Font::Title, t.t1, Align::Left);
        if !app.available() {
            c.badge(x + nw + 8.0, r.y + 23.5, s.coming_soon, t.accent);
        } else if !why.is_empty() {
            c.badge(x + nw + 8.0, r.y + 23.5, s.broken, t.red);
        } else if app.retired() && self.searching() {
            c.badge(x + nw + 8.0, r.y + 23.5, tr("No longer updated"), t.t3);
        }
        let dh = c.text_height(&does, tw, Font::Small);
        c.text_block(&does, rect(x, r.y + 36.0, tw, dh), Font::Small, t.t2);
        if !why.is_empty() {
            let bg = if t.dark { Color::hex(0x242426) } else { Color::hex(0xffffff) };
            let wh = c.text_height(&why, tw, Font::Small);
            c.text_block(&why, rect(x, r.y + 38.0 + dh, tw, wh), Font::Small, parts::readable(t.red, bg));
        }
        if let Some(label) = self.tools_button(i).filter(|_| self.installed[i]) {
            let bw = c.btn_w(&Btn::new(label));
            self.button(c, rect(x, r.y + 36.0 + dh + 10.0, bw, parts::BTN_SMALL_H), label, false, Some(Id::Tools(i)));
        }
        if let Some(p) = self.tools_progress(i).filter(|_| self.installed[i]) {
            c.progress(rect(x, r.bottom() - 7.0, tw, 3.0), p, &("other", i));
        }
        let buttons = self.other_buttons(c, i);
        let mut bx = r.right() - 14.0;
        if self.installed[i] {
            self.paint_dots(c, i, rect(bx - 28.0, r.y + (r.h - 28.0) / 2.0, 28.0, 28.0));
            bx -= 36.0;
        }
        for (label, bw, main, id) in buttons.into_iter().rev() {
            bx -= bw;
            self.button(c, rect(bx, r.y + (r.h - parts::BTN_H) / 2.0, bw, parts::BTN_H), label, main, id);
            bx -= 8.0;
        }
    }

    // ───────────────────────── installs that wait for each other ─────────────────────────

    /// What runs now is an install or an update of one app, asked for here: another can wait behind it.
    fn installs(&self) -> bool {
        self.busy.is_some_and(|(_, install)| install)
    }

    /// The apps "Install all" would add: every one that can be, but those that do not fully work yet and those that get
    /// no more updates.
    fn can_install_all(&self) -> Vec<usize> {
        apps::SHOWN
            .into_iter()
            .filter(|&i| {
                let app = ALL[i];
                !self.installed[i]
                    && app.available()
                    && app.broken().is_none()
                    && !app.retired()
                    && !self.queue.contains(&i)
                    && !matches!(self.busy, Some((k, _)) if k == i)
            })
            .collect()
    }

    /// Install: now, or after the one that runs. Asked again while it waits: no longer.
    pub fn ask_install(&mut self, i: usize, cx: &mut Cx) {
        if let Some(k) = self.queue.iter().position(|q| *q == i) {
            self.queue.remove(k);
        } else if self.installs() {
            if !matches!(self.busy, Some((k, _)) if k == i) {
                self.queue.push(i);
            }
        } else {
            self.run(i, true, cx);
        }
    }

    pub fn install_all(&mut self, cx: &mut Cx) {
        let mut list = self.can_install_all();
        if list.is_empty() || (self.installing() && !self.installs()) {
            return;
        }
        if !self.installs() {
            let first = list.remove(0);
            self.run(first, true, cx);
        }
        self.queue.extend(list);
    }

    /// An install is over (`ok`): the next one starts; after a failure, the others are given up (they would fail the
    /// same way, one message after the other).
    pub fn next_install(&mut self, ok: bool, cx: &mut Cx) {
        if !ok {
            self.queue.clear();
        }
        while self.busy.is_none() && !self.queue.is_empty() {
            let i = self.queue.remove(0);
            // (it may have come with an app that needs it)
            if !self.installed[i] {
                self.run(i, true, cx);
                if self.busy.is_none() {
                    // another installer runs (Repair, another window): nothing waits for ever
                    self.queue.clear();
                }
            }
        }
    }

    // ───────────────────────── updates without a download ─────────────────────────

    /// The installed apps the kept installer has a newer version of.
    pub fn kept_offers(&self) -> Vec<(usize, String)> {
        apps::SHOWN.iter().filter_map(|&i| self.app_offer(i).filter(|o| o.source == versions::Source::Kept).map(|o| (i, o.version))).collect()
    }
}

/// Every app of the groups, once: checked by a test, and the order of `apps::SHOWN`.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_groups_hold_every_app_in_the_order_of_shown() {
        let all: Vec<usize> = GROUPS.iter().flat_map(|g| g.1.iter().copied()).chain(apps::RETIRED.map(|a| a as usize)).collect();
        assert!(GROUPS.iter().all(|g| g.1.iter().all(|&i| !ALL[i].retired())));
        assert_eq!(all, apps::SHOWN.to_vec());
        assert_eq!(all.len(), apps::COUNT);
        for (name, _) in GROUPS {
            assert!(include_str!("pages/i18n.rs").contains(&format!("\"{name}\" => ")), "{name}");
        }
    }

    #[test]
    fn what_a_search_finds() {
        let web = ["Plume Web", "Web browser", "The light browser: sleeping tabs, a built-in blocker."];
        assert_eq!(rank("w", web), Some(0));
        assert_eq!(rank("WEB", web), Some(0));
        assert_eq!(rank("plume w", web), Some(0));
        assert_eq!(rank("brow", web), Some(1));
        assert_eq!(rank("tabs", web), Some(2));
        assert_eq!(rank("ro", web), Some(2), "inside a word");
        // one letter inside a word is not an answer: every app would be one
        assert_eq!(rank("o", web), None);
        assert_eq!(rank("music", web), None);
        // spaces around, and accents either way
        let fr = ["Plume Clean", "Libérer de la place", "Voyez ce qui remplit vos disques."];
        assert_eq!(rank(" liberer ", fr), Some(1));
        assert_eq!(rank("LIBÉR", fr), Some(1));
    }

    #[test]
    fn tiles_side_by_side() {
        assert_eq!([150.0, 380.0, 410.0, 628.0, 730.0, 888.0, 1240.0].map(columns), [1, 1, 2, 3, 3, 4, 4]);
    }
}
