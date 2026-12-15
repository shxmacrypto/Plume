//! Community playlists in the window (community.rs speaks to the site): "Share on Plume Music" and its dialog, the
//! home's row of published playlists, and their pages (their songs matched to YouTube Music songs the way imported
//! playlists are).

use super::{App, Card, CardKind, Hit, Modal, View, homemix::MadeView, liquid::Pane, with_app};
use crate::{
    community::{self, Cache, Failed, Published, Share},
    i18n::{fill, tr},
    library::Track,
};
use plume_ui::{Align, Canvas, Color, Cx, Font, Pt, Rect, rect};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

/// A song looked for (its `ident`) and the song found.
type Found = (String, Option<Track>);

pub struct Community {
    pub cache: Cache,
    pub loaded: bool,
    pub fetching: bool,
    next_fetch: Instant,
    /// Songs without a YouTube id, looked for on YouTube Music: by `taste::ident`, the song found (None: none).
    pub matched: HashMap<String, Option<Track>>,
    /// Community playlists whose songs are being looked for.
    pub matching: HashSet<String>,
    /// When the last share went (one a minute).
    pub shared_at: Option<Instant>,
    /// For the tests: shares sent.
    pub sent: u32,
}

impl Community {
    pub fn new() -> Community {
        Community {
            cache: Cache::default(),
            loaded: false,
            fetching: false,
            next_fetch: Instant::now() + Duration::from_secs(4),
            matched: HashMap::new(),
            matching: HashSet::new(),
            shared_at: None,
            sent: 0,
        }
    }
}

/// The share dialog: what goes, which of its two fields has the text box, and how far it is.
#[derive(Clone, Debug, PartialEq)]
pub struct ShareAsk {
    pub share: Share,
    pub stage: ShareStage,
    /// The list of the songs sent: how far it is scrolled, how far it can be, where it is on screen.
    pub scroll: f32,
    pub max: f32,
    pub list: Rect,
}

/// One song's line in the share dialog's list: exactly what is sent of it.
const LIST_ROW: f32 = 20.0;
/// The list shows this many lines at once; more scroll.
const LIST_ROWS: usize = 8;

/// The line of a song in the share dialog.
fn share_line(s: &community::Song, from_file_name: bool) -> String {
    let mut l = if s.artist.is_empty() { s.title.clone() } else { format!("{} — {}", s.title, s.artist) };
    if from_file_name {
        l.push_str("  ");
        l.push_str(tr("(file name)"));
    }
    l
}

#[derive(Clone, Debug, PartialEq)]
pub enum ShareStage {
    Ask,
    Sending,
    Sent,
    Failed(String),
}

fn key_of(s: &community::Song) -> String {
    crate::taste::ident(&Track { title: s.title.clone(), artist: s.artist.clone(), ..Default::default() })
}

/// The sentence for each way a share can fail.
fn failure(f: &Failed) -> String {
    match f {
        Failed::Network => tr("Could not reach Plume's site. Check your connection and try again.").into(),
        Failed::Busy => tr("Too many playlists are being shared right now. Try again in a few minutes.").into(),
        Failed::Off => tr("Sharing is switched off for now. Try again another day.").into(),
        Failed::Refused(why) => fill(tr("Plume's site refused this playlist ({s})."), &[why]),
        Failed::Relay => tr("Plume's site could not pass it on. Try again later.").into(),
    }
}

impl App {
    /// At launch: the last list read, from its file on another thread.
    pub fn community_load(&mut self) {
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let cache = Cache::load();
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.community.cache = cache;
                    app.community.loaded = true;
                    app.community_show();
                    if app.view == View::Home {
                        cx.repaint();
                    }
                }
            });
        });
    }

    fn community_show(&mut self) {
        for t in self.community.cache.list.iter().flat_map(|p| p.songs.iter()).filter_map(community::track_of) {
            if !self.lib.tracks.contains_key(&t.key) {
                self.lib.tracks.insert(t.key.clone(), Track { added: 0, ..t });
            }
        }
        self.rows_for = None;
    }

    /// Every tick: the published list, read again every few hours (never before the window is up).
    pub fn community_tick(&mut self) {
        let now = Instant::now();
        if !self.community.loaded || self.community.fetching || now < self.community.next_fetch {
            return;
        }
        self.community.next_fetch = now + Duration::from_secs(60);
        let Some(base) = community::base() else { return };
        if crate::library::now() < self.community.cache.fetched + community::EVERY {
            return;
        }
        self.community.fetching = true;
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let r = community::fetch(&base);
            sender.send(move |h, cx| {
                let Some(app) = with_app(h) else { return };
                app.community.fetching = false;
                match r {
                    Ok(list) => {
                        // missing or broken: no row (what the site says now counts)
                        app.community.cache.list = list.unwrap_or_default();
                        app.community.cache.fetched = crate::library::now();
                        app.community.cache.save();
                        app.community_show();
                    }
                    // no network: what was read before stays; asked again in half an hour
                    Err(e) => {
                        app.note(format!("community list not read: {e}"));
                        app.community.next_fetch = Instant::now() + Duration::from_secs(1800);
                    }
                }
                if matches!(app.view, View::Home | View::Made(_)) {
                    cx.repaint();
                }
            });
        });
    }

    fn published(&self, id: &str) -> Option<&Published> {
        self.community.cache.list.iter().find(|p| p.id == id)
    }

    /// The home's row of community playlists (none when the list is empty or could not be read).
    pub fn paint_community_row(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, page: Rect) -> f32 {
        if self.community.cache.list.is_empty() {
            return y;
        }
        let cards: Vec<Card> = self
            .community
            .cache
            .list
            .iter()
            .take(12)
            .map(|p| {
                let n = fill(tr("{n} songs"), &[&p.songs.len().to_string()]);
                Card {
                    kind: CardKind::Made(format!("comm:{}", p.id)),
                    title: p.name.clone(),
                    sub: if p.by.is_empty() { n } else { format!("{} · {n}", fill(tr("by {s}"), &[&p.by])) },
                    cover: None,
                }
            })
            .collect();
        let y = self.section(c, x, y, w, tr("Community playlists"));
        self.cards_grid(c, x, y, w, page, cards, true, false)
    }

    /// A community playlist as a page: its songs that can be played (those with a YouTube id, and those found).
    pub fn community_view(&self, id: &str) -> Option<MadeView> {
        let p = self.published(id)?;
        let mut tracks = Vec::new();
        let (mut looking, mut missing) = (0, 0);
        let mut seen = HashSet::new();
        for s in &p.songs {
            let t = match community::track_of(s) {
                Some(t) => Some(t),
                None => match self.community.matched.get(&key_of(s)) {
                    Some(Some(t)) => Some(t.clone()),
                    Some(None) => {
                        missing += 1;
                        None
                    }
                    None => {
                        looking += 1;
                        None
                    }
                },
            };
            // (explicit songs stay out when the person does not want them)
            if let Some(t) = t.filter(|t| self.set.explicit || !t.explicit)
                && seen.insert(t.key.clone())
            {
                tracks.push(t);
            }
        }
        let mut line = String::new();
        if !p.by.is_empty() {
            line = fill(tr("by {s}"), &[&p.by]);
        }
        if !p.description.is_empty() {
            line = if line.is_empty() { p.description.clone() } else { format!("{line} · {}", p.description) };
        }
        let note = if looking > 0 && self.community.matching.contains(id) {
            Some(fill(tr("Finding {n} songs on YouTube Music…"), &[&looking.to_string()]))
        } else if missing > 0 {
            Some(fill(tr("{n} songs were not found on YouTube Music."), &[&missing.to_string()]))
        } else {
            None
        };
        Some(MadeView { label: tr("Community playlist").into(), title: p.name.clone(), line, note, tracks, saved: self.community.cache.saved.get(id).cloned() })
    }

    /// The songs of a community playlist that have no YouTube id: looked for on YouTube Music, four at a time.
    pub fn community_match(&mut self, view_id: &str) {
        let Some(id) = view_id.strip_prefix("comm:") else { return };
        if self.community.matching.contains(id) {
            return;
        }
        let Some(p) = self.published(id) else { return };
        let todo: Vec<community::Song> =
            p.songs.iter().filter(|s| community::track_of(s).is_none() && !self.community.matched.contains_key(&key_of(s))).cloned().collect();
        if todo.is_empty() {
            return;
        }
        self.community.matching.insert(id.to_string());
        // (a test window asks only the fake YouTube Music it is given)
        #[cfg(feature = "test-hook")]
        let offline = std::env::var_os("PLUME_MUSIC_TEST_PORT").is_some() && std::env::var_os("PLUME_MUSIC_YTM").is_none();
        #[cfg(not(feature = "test-hook"))]
        let offline = false;
        let prefer = self.set.want_explicit();
        let sender = self.win.sender();
        let id = id.to_string();
        std::thread::spawn(move || {
            let todo = Arc::new(todo);
            let next = Arc::new(AtomicUsize::new(0));
            let found: Arc<Mutex<Vec<Found>>> = Arc::new(Mutex::new(Vec::new()));
            let workers: Vec<_> = (0..4)
                .map(|_| {
                    let (todo, next, found) = (todo.clone(), next.clone(), found.clone());
                    std::thread::spawn(move || {
                        loop {
                            let i = next.fetch_add(1, Ordering::SeqCst);
                            let Some(s) = todo.get(i) else { break };
                            let want = Track { title: s.title.clone(), artist: s.artist.clone(), album: s.album.clone(), dur: s.dur, ..Default::default() };
                            let got = if offline { None } else { crate::yt::find_match(&want, prefer) };
                            found.lock().unwrap().push((key_of(s), got));
                        }
                    })
                })
                .collect();
            for w in workers {
                let _ = w.join();
            }
            let found = std::mem::take(&mut *found.lock().unwrap());
            sender.send(move |h, cx| {
                let Some(app) = with_app(h) else { return };
                app.community.matching.remove(&id);
                for (k, t) in found {
                    if let Some(t) = &t
                        && !app.lib.tracks.contains_key(&t.key)
                    {
                        app.lib.tracks.insert(t.key.clone(), Track { added: 0, ..t.clone() });
                    }
                    app.community.matched.insert(k, t);
                }
                app.rows_for = None;
                cx.repaint();
            });
        });
    }

    // ───────────────────────── sharing ─────────────────────────

    /// "Share on Plume Music" in a playlist's menu: the dialog, with what would be sent.
    pub fn share_open(&mut self, pid: &str, cx: &mut Cx) {
        let Some(pl) = self.lib.playlist(pid) else { return };
        let tracks: Vec<Track> = pl.tracks.iter().filter_map(|k| self.lib.tracks.get(k).cloned()).collect();
        let share = Share::new(&pl.name, &tracks);
        self.modal = Some(Modal::Share(ShareAsk { share, stage: ShareStage::Ask, scroll: 0.0, max: 0.0, list: Rect::default() }));
        self.edit_for = None;
        self.edit_shown = None;
        cx.repaint();
    }

    /// A click on one of the dialog's two fields: the text box goes there.
    pub fn share_field(&mut self, f: &'static str) {
        if matches!(&self.modal, Some(Modal::Share(a)) if a.stage == ShareStage::Ask || matches!(a.stage, ShareStage::Failed(_))) {
            self.edit_for = Some(if f == "by" { "share_by" } else { "share_desc" });
        }
    }

    /// What is typed in a field of the dialog.
    pub fn share_typed(&mut self, text: String, cx: &mut Cx) {
        let by = self.edit_for == Some("share_by");
        if let Some(Modal::Share(a)) = &mut self.modal {
            let max = if by { community::MAX_BY } else { community::MAX_DESC };
            let text: String = text.chars().take(max).collect();
            if by {
                a.share.by = text;
            } else {
                a.share.description = text;
            }
        }
        cx.repaint();
    }

    /// The text of the field that has the text box.
    pub fn share_text(&self, which: &str) -> String {
        match &self.modal {
            Some(Modal::Share(a)) if which == "share_by" => a.share.by.clone(),
            Some(Modal::Share(a)) => a.share.description.clone(),
            _ => String::new(),
        }
    }

    /// "Send": exactly what the dialog shows goes to the relay (one share a minute).
    pub fn share_send(&mut self, cx: &mut Cx) {
        let Some(Modal::Share(a)) = self.modal.clone() else { return };
        match a.stage {
            ShareStage::Sending => return,
            ShareStage::Sent => {
                self.close_modal(cx);
                return;
            }
            _ => {}
        }
        let set = |app: &mut App, stage: ShareStage| {
            if let Some(Modal::Share(a)) = &mut app.modal {
                a.stage = stage;
            }
        };
        if !a.share.ready() {
            set(self, ShareStage::Failed(tr("A playlist needs at least 2 songs to be shared.").into()));
            return;
        }
        if let Some(at) = self.community.shared_at {
            let left = community::SHARE_GAP.saturating_sub(at.elapsed().as_secs());
            if left > 0 {
                set(self, ShareStage::Failed(fill(tr("One share a minute: try again in {n} s."), &[&left.to_string()])));
                cx.repaint();
                return;
            }
        }
        let Some(base) = community::base() else {
            set(self, ShareStage::Failed(failure(&Failed::Off)));
            return;
        };
        // (one id for this dialog, made at its first Send)
        let mut a = a;
        if a.share.nonce.is_empty() {
            a.share.nonce = community::new_nonce();
            if let Some(Modal::Share(m)) = &mut self.modal {
                m.share.nonce = a.share.nonce.clone();
            }
        }
        self.community.shared_at = Some(Instant::now());
        self.community.sent += 1;
        set(self, ShareStage::Sending);
        if self.edit_for.is_some_and(|e| e.starts_with("share")) {
            self.edit_for = None;
        }
        let body = a.share.body();
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let r = community::send(&base, &body);
            sender.send(move |h, cx| {
                let Some(app) = with_app(h) else { return };
                if let Some(Modal::Share(a)) = &mut app.modal {
                    a.stage = match r {
                        Ok(()) => ShareStage::Sent,
                        Err(f) => ShareStage::Failed(failure(&f)),
                    };
                }
                cx.repaint();
            });
        });
        cx.repaint();
    }

    /// The wheel over the share dialog's list of songs. True: it was there.
    pub fn share_wheel(&mut self, p: Pt, dy: f32) -> bool {
        let Some(Modal::Share(a)) = &mut self.modal else { return false };
        if !a.list.contains(p) {
            return false;
        }
        a.scroll = (a.scroll - dy * LIST_ROW * 3.0).clamp(0.0, a.max);
        true
    }

    /// The share dialog; returns where the text box goes.
    pub fn paint_share(&mut self, c: &mut Canvas, w: f32, h: f32) -> Option<Rect> {
        let Some(Modal::Share(a)) = self.modal.clone() else { return None };
        let p = self.pal.clone();
        c.fill(rect(0.0, 0.0, w, h), Color::hex(0).fade(if p.dark { 0.5 } else { 0.28 }));
        let mw = (w - 80.0).min(560.0);
        let iw = mw - 56.0;
        let s = &a.share;
        let asking = matches!(a.stage, ShareStage::Ask | ShareStage::Failed(_));
        // what goes, in words
        let mut what = format!(
            "{}\n\n",
            tr("This playlist is sent to the Plume team. If they like it, it appears in the Community playlists on everyone's home. What is sent:")
        );
        what.push_str(&format!("· {}\n", fill(tr("Name: {s}"), &[&s.name])));
        let files = s.songs.iter().filter(|x| x.yt.is_none()).count();
        if s.songs.len() > files {
            let n = (s.songs.len() - files).to_string();
            what.push_str(&format!("· {}\n", fill(tr("{n} songs: title, artist, album, length and YouTube link"), &[&n])));
        }
        if files > 0 {
            what.push_str(&format!("· {}\n", fill(tr("{n} songs that are only files on your PC: their title and artist only"), &[&files.to_string()])));
        }
        let named = s.from_file_name.iter().filter(|x| **x).count();
        if named > 0 {
            what.push_str(&format!(
                "· {}\n",
                fill(
                    tr("Files with no title in their tags: {n}. The name of the file (without its extension) is sent as the title, marked below"),
                    &[&named.to_string()]
                )
            ));
        }
        if s.left_out > 0 {
            what.push_str(&format!("· {}\n", fill(tr("{n} songs are not sent (past 300, or without a title)"), &[&s.left_out.to_string()])));
        }
        what.push_str(tr("Nothing else: no account, no file path, nothing about your PC."));
        // every song sent, one line each, in a list that scrolls
        let lines: Vec<String> = s.songs.iter().enumerate().map(|(i, x)| share_line(x, s.from_file_name.get(i).copied().unwrap_or(false))).collect();
        let full_list = lines.len().min(LIST_ROWS) as f32 * LIST_ROW + 12.0;
        let status = match &a.stage {
            ShareStage::Ask => None,
            ShareStage::Sending => Some((tr("Sending…").to_string(), p.t2)),
            ShareStage::Sent => Some((tr("Sent. The Plume team looks at it before it appears on everyone's home.").to_string(), p.accent)),
            ShareStage::Failed(e) => Some((e.clone(), Color::hex(0xff453a))),
        };
        let body_h = c.text_height(&what, iw, Font::Small) + 8.0;
        let status_h = status.as_ref().map_or(0.0, |(t, _)| c.text_height(t, iw, Font::BodyBold) + 14.0);
        let fields_h = if asking { 2.0 * 66.0 } else { 0.0 };
        // in a short window the list of songs (it scrolls) gives up rows, down to one, so that the dialog and its
        // buttons stay on screen (before: 8 rows always; in a long language, or with a sentence after a failed send,
        // Send and Cancel went below the window)
        let rest = 72.0 + body_h + 10.0 + fields_h + status_h + 72.0;
        let list_h = full_list.min((h - 20.0 - rest).max(LIST_ROW + 12.0));
        let mh = rest + list_h;
        let b = rect((w - mw) / 2.0, ((h - mh) / 2.0).max(10.0), mw, mh);
        if self.set.glass {
            self.glass_copy(c, Pane::Menu);
            self.glass_pane(c, b, 22.0, Pane::Menu);
        } else {
            c.fill_round(b, 20.0, p.solid);
            c.stroke_round(b, 20.0, p.ring, 1.0);
        }
        // clicks stop at the dialog
        self.hits.add(rect(0.0, 0.0, w, h), Hit::Nothing);
        c.text(tr("Share on Plume Music"), rect(b.x + 28.0, b.y + 24.0, iw, 28.0), Font::Large, p.t1, Align::Left);
        let mut y = b.y + 64.0;
        c.text_block(&what, rect(b.x + 28.0, y, iw, body_h), Font::Small, p.t2);
        y += body_h;
        let lr = rect(b.x + 28.0, y, iw, list_h);
        let max = (lines.len() as f32 * LIST_ROW + 12.0 - list_h).max(0.0);
        let scroll = a.scroll.clamp(0.0, max);
        if let Some(Modal::Share(m)) = &mut self.modal {
            m.list = lr;
            m.max = max;
            m.scroll = scroll;
        }
        c.fill_round(lr, 10.0, p.fill.over(p.solid));
        c.clip(lr.inset_xy(0.0, 4.0));
        let first = (scroll / LIST_ROW) as usize;
        for (i, l) in lines.iter().enumerate().skip(first).take(LIST_ROWS + 1) {
            let ry = lr.y + 6.0 + i as f32 * LIST_ROW - scroll;
            c.text(l, rect(lr.x + 12.0, ry, lr.w - 30.0, LIST_ROW), Font::Small, p.t1, Align::Left);
        }
        c.unclip();
        if max > 0.0 {
            // where the view is in the list
            let th = (lr.h * lr.h / (lr.h + max)).max(18.0);
            let ty = lr.y + (lr.h - th) * (scroll / max);
            c.fill_round(rect(lr.right() - 9.0, ty + 3.0, 4.0, th - 6.0), 2.0, p.t3);
        }
        y += list_h + 10.0;
        let mut field = None;
        if asking {
            for (which, label, hit) in
                [("share_desc", tr("A few words about it (optional)"), Hit::Share("desc")), ("share_by", tr("Sign with a name (optional)"), Hit::Share("by"))]
            {
                c.text(label, rect(b.x + 28.0, y + 4.0, iw, 18.0), Font::SmallBold, p.t2, Align::Left);
                let f = rect(b.x + 28.0, y + 22.0, iw, 38.0);
                let on = self.edit_for == Some(which);
                c.fill_round(f, 10.0, p.fill.over(p.solid));
                c.stroke_round(f, 10.0, if on { p.accent } else { p.ring }, if on { 1.5 } else { 1.0 });
                c.icon(&plume_ui::icons::PENCIL, rect(f.x + 13.0, f.y + 10.0, 18.0, 18.0), p.t3);
                if !on {
                    c.text(&self.share_text(which), rect(f.x + 40.0, f.y, f.w - 52.0, f.h), Font::Body, p.t1, Align::Left);
                } else {
                    field = Some(f);
                }
                self.hits.add(f, hit);
                y += 66.0;
            }
        }
        if let Some((t, col)) = &status {
            c.text_block(t, rect(b.x + 28.0, y + 6.0, iw, status_h), Font::BodyBold, *col);
        }
        let by = b.bottom() - 60.0;
        let mut x = b.right() - 28.0;
        let ok = match a.stage {
            ShareStage::Sent => None,
            ShareStage::Sending => Some(tr("Sending…")),
            _ => Some(tr("Send")),
        };
        if let Some(ok) = ok {
            let bw = c.text_width(ok, Font::BodyBold) + 40.0;
            x -= bw;
            self.pill(c, rect(x, by, bw, 36.0), ok, true, Hit::ModalOk);
            x -= 10.0;
        }
        let cancel = if matches!(a.stage, ShareStage::Sent) { tr("Close") } else { tr("Cancel") };
        let cw = c.text_width(cancel, Font::BodyBold) + 36.0;
        x -= cw;
        self.pill(c, rect(x, by, cw, 36.0), cancel, false, Hit::ModalCancel);
        field
    }
}

/// For the tests: the published list, the matching, the share dialog ({"refresh": true} reads the list now).
#[cfg(feature = "test-hook")]
pub fn hook(app: &mut App, cmd: &serde_json::Value) -> serde_json::Value {
    use serde_json::json;
    if cmd["refresh"].as_bool() == Some(true) {
        app.community.cache.fetched = 0;
        app.community.next_fetch = Instant::now();
    }
    if cmd["unlimit"].as_bool() == Some(true) {
        app.community.shared_at = None;
    }
    let share = match &app.modal {
        Some(Modal::Share(a)) => json!({
            "stage": format!("{:?}", a.stage),
            "body": a.share.body(),
            "left_out": a.share.left_out,
            // every line of the dialog's list of songs, and the list (scrolled, how far it can be, where)
            "lines": a.share.songs.iter().enumerate().map(|(i, x)| share_line(x, a.share.from_file_name.get(i).copied().unwrap_or(false))).collect::<Vec<_>>(),
            "list": { "scroll": a.scroll, "max": a.max, "rect": [a.list.x, a.list.y, a.list.w, a.list.h] },
        }),
        _ => json!(null),
    };
    json!({
        "loaded": app.community.loaded,
        "fetching": app.community.fetching,
        "fetched": app.community.cache.fetched,
        "list": app.community.cache.list.iter().map(|p| json!({ "id": p.id, "name": p.name, "by": p.by, "pinned": p.pinned, "n": p.songs.len() })).collect::<Vec<_>>(),
        "matched": app.community.matched.iter().map(|(k, t)| json!([k, t.as_ref().map(|t| t.key.clone())])).collect::<Vec<_>>(),
        "matching": app.community.matching.iter().collect::<Vec<_>>(),
        "sent": app.community.sent,
        // community cards on the page last drawn (the home's row), in their order
        "cards": app.cards.iter().enumerate().filter_map(|(i, c)| match &c.kind {
            CardKind::Made(id) if id.starts_with("comm:") => Some(json!([i, id[5..].to_string()])),
            _ => None,
        }).collect::<Vec<_>>(),
        "share": share,
        "base": community::base(),
    })
}
