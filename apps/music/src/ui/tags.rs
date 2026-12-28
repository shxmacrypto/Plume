//! "Edit song info": what the files of one or several songs say (title, artist, album, year, number, cover).

use super::{App, Hit, Modal, with_app};
use crate::{
    art,
    i18n::{fill, filled, tr},
    library,
    tags::{self, Cover, Edit, Fail, Info},
};
use plume_ui::{Align, Btn, Canvas, Cx, Font, Rect, parts::BTN_H, rect};
use std::path::PathBuf;

/// The fields, as the text box names them; the last two are numbers.
pub const FIELDS: [&str; 5] = ["tag_title", "tag_artist", "tag_album", "tag_year", "tag_no"];

#[derive(Clone, Debug, PartialEq)]
pub enum TagStage {
    /// The files are being read.
    Reading,
    Ask,
    Saving(usize),
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Pic {
    Keep,
    Remove,
    Set(PathBuf),
}

/// What is asked in the dialog.
#[derive(Clone, Debug)]
pub struct TagAsk {
    /// Songs and their files.
    pub songs: Vec<(String, PathBuf)>,
    /// How many were asked for (those that went well leave `songs`).
    asked: usize,
    pub stage: TagStage,
    /// What is written in each field.
    pub text: [String; 5],
    /// What the files say (the same as `text` until the person types).
    was: [String; 5],
    /// The files do not say the same.
    pub mixed: [bool; 5],
    pub pic: Pic,
}

fn number(n: u32) -> String {
    if n == 0 { String::new() } else { n.to_string() }
}

fn texts(i: &Info) -> [String; 5] {
    [i.title.clone(), i.artist.clone(), i.album.clone(), number(i.year), number(i.no)]
}

impl TagAsk {
    fn many(&self) -> bool {
        self.asked > 1
    }

    /// The fields of the dialog: a title and a number belong to one song.
    pub fn fields(&self) -> impl Iterator<Item = usize> + use<> {
        let many = self.many();
        (0..5).filter(move |i| !many || !matches!(i, 0 | 4))
    }

    fn fill(&mut self, all: &[Info]) {
        let Some(first) = all.first().map(texts) else { return };
        for (i, t) in first.into_iter().enumerate() {
            self.mixed[i] = all.iter().any(|a| texts(a)[i] != t);
            self.was[i] = if self.mixed[i] { String::new() } else { t };
        }
        self.text = self.was.clone();
    }

    fn typed(&mut self, i: usize, t: &str) {
        let t: String = match i {
            // (as it was, longer than a new one can be: not a change)
            _ if t == self.was[i] => t.to_string(),
            3 => t.chars().filter(char::is_ascii_digit).take(4).collect(),
            4 => t.chars().filter(char::is_ascii_digit).take(5).collect(),
            _ => t.chars().take(tags::MAX_TEXT).collect(),
        };
        self.text[i] = t;
    }

    /// What was changed (nothing else is written).
    fn edit(&self) -> Edit {
        let t = |i: usize| (self.text[i] != self.was[i]).then(|| self.text[i].trim().to_string());
        let n = |i: usize| t(i).map(|t| t.parse().unwrap_or(0));
        Edit { title: t(0), artist: t(1), album: t(2), year: n(3), no: n(4), cover: Cover::Keep }
    }
}

fn why(f: &Fail) -> &'static str {
    match f {
        Fail::Held => tr("The file is read-only or open in another program: it was left as it was."),
        Fail::Full => tr("The disk is full: the file was left as it was."),
        Fail::Kind => tr("The information of this kind of file cannot be changed."),
        Fail::Check(_) | Fail::Other(_) => tr("The change did not go well: the file was left as it was."),
    }
}

impl App {
    /// The dialog, for the songs that are files on this PC.
    pub fn tags_open(&mut self, keys: &[String], cx: &mut Cx) {
        let mut songs: Vec<(String, PathBuf)> = Vec::new();
        for k in keys {
            if let Some(p) = self.lib.tracks.get(k).filter(|t| t.local()).and_then(|t| t.path.clone())
                && !songs.iter().any(|s| s.0 == *k)
            {
                songs.push((k.clone(), p));
            }
        }
        if songs.is_empty() {
            return;
        }
        let paths: Vec<PathBuf> = songs.iter().map(|s| s.1.clone()).collect();
        let empty = <[String; 5]>::default();
        self.modal = Some(Modal::Tags(TagAsk {
            asked: songs.len(),
            songs: songs.clone(),
            stage: TagStage::Reading,
            text: empty.clone(),
            was: empty,
            mixed: [false; 5],
            pic: Pic::Keep,
        }));
        self.edit_for = None;
        self.edit_shown = None;
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let read: Vec<Result<Info, Fail>> = paths.iter().map(|p| tags::read(p)).collect();
            sender.send(move |h, cx| {
                let Some(app) = with_app(h) else { return };
                let Some(Modal::Tags(a)) = &mut app.modal else { return };
                if a.stage != TagStage::Reading || a.songs != songs {
                    return;
                }
                // (files that cannot be read are said when they are written)
                let good: Vec<Info> = read.iter().filter_map(|r| r.as_ref().ok().cloned()).collect();
                match read.iter().find_map(|r| r.as_ref().err()) {
                    Some(e) if good.is_empty() => a.stage = TagStage::Failed(why(e).into()),
                    _ => {
                        a.fill(&good);
                        a.stage = TagStage::Ask;
                        app.edit_for = Some(FIELDS[if songs.len() > 1 { 1 } else { 0 }]);
                    }
                }
                cx.repaint();
            });
        });
        cx.repaint();
    }

    /// The changes can be typed now.
    fn tags_asking(&self) -> bool {
        matches!(&self.modal, Some(Modal::Tags(a)) if matches!(a.stage, TagStage::Ask | TagStage::Failed(_)))
    }

    /// A click in the dialog.
    pub fn tags_hit(&mut self, what: &'static str, cx: &mut Cx) {
        if !self.tags_asking() {
            return;
        }
        match what {
            "pick" => {
                let Some(f) = plume_ui::dialogs::pick_files(self.win.hwnd, tr("Choose a picture…")).into_iter().next() else { return };
                let good = std::fs::metadata(&f).is_ok_and(|m| m.len() <= tags::MAX_COVER) && std::fs::read(&f).is_ok_and(|b| tags::picture_kind(&b).is_some());
                let Some(Modal::Tags(a)) = &mut self.modal else { return };
                if good {
                    a.pic = Pic::Set(f.clone());
                    if matches!(a.stage, TagStage::Failed(_)) {
                        a.stage = TagStage::Ask;
                    }
                    // (the same file, changed since it was last chosen)
                    self.forget_cover(&format!("pic:{}", f.display()));
                } else {
                    a.stage = TagStage::Failed(tr("This picture cannot be used (PNG, JPEG, GIF or BMP, 12 MB at most).").into());
                }
            }
            "remove" => {
                if let Some(Modal::Tags(a)) = &mut self.modal {
                    a.pic = if a.pic == Pic::Remove { Pic::Keep } else { Pic::Remove };
                }
            }
            field => self.edit_for = Some(field),
        }
        cx.repaint();
    }

    pub fn tags_typed(&mut self, text: &str, cx: &mut Cx) {
        let i = FIELDS.iter().position(|f| Some(*f) == self.edit_for);
        if let (Some(i), Some(Modal::Tags(a))) = (i, &mut self.modal) {
            a.typed(i, text);
        }
        cx.repaint();
    }

    pub fn tags_text(&self, field: &str) -> String {
        match (&self.modal, FIELDS.iter().position(|f| *f == field)) {
            (Some(Modal::Tags(a)), Some(i)) => a.text[i].clone(),
            _ => String::new(),
        }
    }

    /// Tab (or Shift+Tab) in the dialog: the next field.
    pub fn tags_tab(&mut self, back: bool, cx: &mut Cx) {
        let Some(Modal::Tags(a)) = &self.modal else { return };
        let all: Vec<&'static str> = a.fields().map(|i| FIELDS[i]).collect();
        let at = all.iter().position(|f| Some(*f) == self.edit_for).unwrap_or(0);
        self.edit_for = Some(all[(at + if back { all.len() - 1 } else { 1 }) % all.len()]);
        cx.repaint();
    }

    /// "Save".
    pub fn tags_save(&mut self, cx: &mut Cx) {
        if !self.tags_asking() {
            return;
        }
        // (what the box holds, even if it was not told yet)
        if let (Some(t), true) = (self.win.edit_text(), self.edit_shown.is_some_and(|e| FIELDS.contains(&e)) && self.edit_shown == self.edit_for) {
            self.tags_typed(&t, cx);
        }
        let Some(Modal::Tags(a)) = &mut self.modal else { return };
        let mut e = a.edit();
        match &a.pic {
            Pic::Keep => {}
            Pic::Remove => e.cover = Cover::Remove,
            Pic::Set(p) => match std::fs::read(p) {
                Ok(b) => e.cover = Cover::Set(b),
                Err(_) => {
                    a.stage = TagStage::Failed(tr("This picture cannot be used (PNG, JPEG, GIF or BMP, 12 MB at most).").into());
                    cx.repaint();
                    return;
                }
            },
        }
        if e == Edit::default() {
            self.close_modal(cx);
            return;
        }
        a.stage = TagStage::Saving(0);
        let songs = a.songs.clone();
        self.edit_for = None;
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let mut out = Vec::new();
            for (i, (k, p)) in songs.iter().enumerate() {
                let r = tags::write(p, &e);
                out.push((k.clone(), r.map(|i| (i, library::read_file(p)))));
                sender.send(move |h, cx| {
                    if let Some(app) = with_app(h)
                        && let Some(Modal::Tags(a)) = &mut app.modal
                        && let TagStage::Saving(n) = &mut a.stage
                    {
                        *n = i + 1;
                        cx.repaint();
                    }
                });
            }
            // (the lyrics are looked for by the title and artist)
            if e.title.is_some() || e.artist.is_some() {
                out.iter().filter(|(_, r)| r.is_ok()).for_each(|(k, _)| crate::lyrics::renamed(k));
            }
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.tags_saved(out, &e, cx);
                }
            });
        });
        cx.repaint();
    }

    #[allow(clippy::type_complexity)]
    fn tags_saved(&mut self, out: Vec<(String, Result<(Info, Option<library::Track>), Fail>)>, e: &Edit, cx: &mut Cx) {
        let (mut done, mut failed) = (0, Vec::new());
        for (k, r) in out {
            match r {
                Ok((_, t)) => {
                    done += 1;
                    if let Some(t) = t {
                        if e.cover != Cover::Keep
                            && let Some(s) = art::source(&t)
                        {
                            self.forget_cover(&s);
                        }
                        self.lib.retag(library::Track { key: k.clone(), ..t }, true);
                    }
                    // (words loaded in advance, for the crossfade: found under the old names)
                    if self.lyr_other.holds(&k) {
                        self.lyr_other = Default::default();
                    }
                    if self.current().is_some_and(|t| t.key == k) {
                        self.update_smtc();
                        // (its words are looked for by its title and artist)
                        if e.title.is_some() || e.artist.is_some() {
                            self.reload_lyrics(false);
                        }
                    }
                }
                Err(f) => {
                    self.note(format!("tags {k}: {f:?}"));
                    failed.push((k, f));
                }
            }
        }
        self.lib.save();
        self.rows_for = None;
        let open = matches!(&self.modal, Some(Modal::Tags(a)) if matches!(a.stage, TagStage::Saving(_)));
        let said = failed.first().map(|(_, f)| {
            let w = why(f);
            if done == 0 {
                w.to_string()
            } else {
                format!("{} {w}", filled("Changed: {a} songs. Not changed: {b}.", &[&done.to_string(), &failed.len().to_string()]))
            }
        });
        match said {
            None => {
                if open {
                    self.close_modal(cx);
                }
                self.say(tr("Song info saved"), cx);
            }
            Some(s) => {
                // (only those that did not go well are left in the dialog)
                if let (true, Some(Modal::Tags(a))) = (open, &mut self.modal) {
                    a.songs.retain(|(k, _)| failed.iter().any(|(f, _)| f == k));
                    a.stage = TagStage::Failed(s);
                } else {
                    self.say(s, cx);
                }
            }
        }
        cx.repaint();
    }

    /// The dialog; returns where the text box goes.
    pub fn paint_tags(&mut self, c: &mut Canvas, w: f32, h: f32) -> Option<Rect> {
        let Some(Modal::Tags(a)) = self.modal.clone() else { return None };
        let p = self.pal.clone();
        let veil = c.veil(w, h, &"dialog");
        self.hits.add(rect(0.0, 0.0, w, h), Hit::Nothing);
        const PIC: f32 = 172.0;
        let mw = (w - 80.0).min(640.0);
        let iw = mw - 56.0;
        let asking = matches!(a.stage, TagStage::Ask | TagStage::Failed(_));
        let mut note = String::from(tr("Written in the file itself: every player shows it."));
        if a.many() {
            note = format!("{} {}", fill(tr("{n} songs"), &[&a.asked.to_string()]) + ".", tr("Only what you change is written, in each of them."));
        }
        let status = match &a.stage {
            TagStage::Reading | TagStage::Ask => None,
            TagStage::Saving(n) if a.many() => Some((format!("{} {n} / {}", tr("Saving…"), a.songs.len()), p.t2)),
            TagStage::Saving(_) => Some((tr("Saving…").to_string(), p.t2)),
            TagStage::Failed(e) => Some((e.clone(), p.skin.red)),
        };
        let note_h = c.text_height(&note, iw, Font::Small) + 10.0;
        let status_h = status.as_ref().map_or(0.0, |(t, _)| c.text_height(t, iw, Font::BodyBold) + 14.0);
        let lines = a.fields().filter(|i| *i < 4).count() as f32;
        let body_h = (lines * 62.0).max(PIC + 2.0 * (BTN_H + 8.0));
        let mh = 62.0 + note_h + body_h + status_h + 20.0 + BTN_H + 24.0;
        let b = self.dialog(c, w, h, mw, mh, veil);
        let title = tr("Edit song info");
        let head = rect(b.x + 28.0, b.y + 22.0, iw, 28.0);
        c.text(title, head, Font::Large, p.t1, Align::Left);
        c.note(head, plume_ui::Role::Heading, title, plume_ui::St::default(), &"dialog title");
        let mut y = b.y + 58.0;
        c.text_block(&note, rect(b.x + 28.0, y, iw, note_h), Font::Small, p.t2);
        y += note_h;
        // the cover, and what can be done with it
        let pr = rect(b.x + 28.0, y, PIC, PIC);
        let src = match &a.pic {
            Pic::Keep => a.songs.first().filter(|_| !a.many()).and_then(|s| self.lib.tracks.get(&s.0)).and_then(art::source),
            Pic::Remove => None,
            Pic::Set(f) => Some(format!("pic:{}", f.display())),
        };
        self.cover(c, src.as_deref(), pr, 12.0, 320);
        let mut by = pr.bottom() + 8.0;
        for (label, hit) in
            [(tr("Choose a picture…"), "pick"), (if a.pic == Pic::Remove { tr("Keep the picture") } else { tr("Remove the picture") }, "remove")]
        {
            let r = rect(pr.x, by, PIC, BTN_H);
            if asking {
                let btn = Btn::new(label);
                self.button(c, r, &btn, Hit::Tags(hit));
                if c.btn_w(&btn) > PIC {
                    c.tip(r, label, &hit);
                }
            }
            by += BTN_H + 8.0;
        }
        // the fields
        let (fx, fw) = (pr.right() + 24.0, iw - PIC - 24.0);
        let mut field = None;
        let mut fy = y - 4.0;
        for i in a.fields() {
            let label = [tr("Title"), tr("Artist"), tr("Album"), tr("Year"), tr("Track number")][i];
            let half = (fw - 12.0) / 2.0;
            let (x, fw) = match i {
                3 if !a.many() => (fx, half),
                4 => (fx + half + 12.0, half),
                _ => (fx, fw),
            };
            let lr = rect(x, fy, fw, 18.0);
            c.text(label, lr, Font::SmallBold, p.t2, Align::Left);
            if c.text_width(label, Font::SmallBold) > fw {
                c.tip(lr, label, &FIELDS[i]);
            }
            let f = rect(x, fy + 20.0, fw, 36.0);
            let on = asking && self.edit_for == Some(FIELDS[i]);
            self.dialog_field(c, f, label, on, Hit::Tags(FIELDS[i]));
            if on {
                field = Some(f);
            } else {
                let mixed = a.mixed[i] && a.text[i].is_empty();
                let (t, col) = if mixed { (tr("Several values"), p.t3) } else { (a.text[i].as_str(), p.t1) };
                c.text(t, rect(f.x + 14.0, f.y, f.w - 26.0, f.h), Font::Body, col, Align::Left);
            }
            if i != 3 || a.many() {
                fy += 62.0;
            }
        }
        y += body_h;
        if let Some((t, col)) = &status {
            c.text_block(t, rect(b.x + 28.0, y + 8.0, iw, status_h), Font::BodyBold, *col);
        }
        let by = b.bottom() - 24.0 - BTN_H;
        let mut x = b.right() - 28.0;
        if asking {
            let ok = Btn::new(tr("Save")).primary();
            let bw = c.btn_w(&ok);
            x -= bw;
            self.button(c, rect(x, by, bw, BTN_H), &ok, Hit::ModalOk);
            x -= 10.0;
        }
        let cancel = if matches!(a.stage, TagStage::Saving(_)) { tr("Close") } else { tr("Cancel") };
        let cw = c.btn_w(&Btn::new(cancel));
        self.pill(c, rect(x - cw, by, cw, BTN_H), cancel, false, Hit::ModalCancel);
        field
    }
}

/// For the tests: the dialog as it is.
#[cfg(feature = "test-hook")]
pub fn hook(app: &App) -> serde_json::Value {
    match &app.modal {
        Some(Modal::Tags(a)) => serde_json::json!({
            "songs": a.songs.iter().map(|s| s.0.clone()).collect::<Vec<_>>(),
            "stage": format!("{:?}", a.stage),
            "text": a.text,
            "mixed": a.mixed,
            "pic": format!("{:?}", a.pic),
            "field": app.edit_for,
        }),
        _ => serde_json::Value::Null,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(n: usize) -> TagAsk {
        TagAsk {
            asked: n,
            songs: (0..n).map(|i| (format!("f:{i}"), PathBuf::from(format!("{i}")))).collect(),
            stage: TagStage::Ask,
            text: Default::default(),
            was: Default::default(),
            mixed: [false; 5],
            pic: Pic::Keep,
        }
    }

    #[test]
    fn only_what_changed_is_written() {
        let i = |t: &str, al: &str, year| Info { title: t.into(), artist: "Mira Holt".into(), album: al.into(), year, no: 2, cover: false };
        let mut a = ask(1);
        a.fill(&[i("One", "Harbour", 2020)]);
        assert_eq!(a.edit(), Edit::default());
        a.typed(0, " Two ");
        a.typed(3, "");
        a.typed(4, "x12 3456");
        assert_eq!(a.edit(), Edit { title: Some("Two".into()), year: Some(0), no: Some(12345), ..Default::default() });
        // longer than what can be typed, and typed as it was (Save with the box open): not a change
        let mut a = ask(1);
        let long = "x".repeat(500);
        a.fill(&[Info { no: 1024, ..i(&long, "Harbour", 2020) }]);
        a.typed(0, &long);
        a.typed(4, "1024");
        assert_eq!(a.edit(), Edit::default());
        a.typed(4, "n1025");
        assert_eq!(a.edit(), Edit { no: Some(1025), ..Default::default() });
        // several songs: what they do not share is not touched unless it is typed
        let mut a = ask(2);
        a.fill(&[i("One", "Harbour", 2020), i("Two", "Comet", 2020)]);
        assert_eq!((a.mixed, a.text[1].as_str(), a.text[3].as_str()), ([true, false, true, false, false], "Mira Holt", "2020"));
        assert_eq!(a.edit(), Edit::default());
        assert_eq!(a.fields().collect::<Vec<_>>(), vec![1, 2, 3]);
        a.typed(2, "Both");
        a.typed(1, "");
        assert_eq!(a.edit(), Edit { artist: Some(String::new()), album: Some("Both".into()), ..Default::default() });
    }
}
