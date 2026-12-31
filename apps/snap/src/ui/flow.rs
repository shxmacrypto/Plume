//! From a request to its end: the frozen screen, what is done with the picture, the recording, sharing.

use super::{
    App, Going, Line, Menu, Page, Pickable, Sending, alive, bar,
    card::{self, Card, choice, icon_choice, main_choice},
    editor, pin, read,
};
use crate::{
    area::Px,
    board::bars::Hit as Tools,
    cli::{Ask, DELAYS, Goal, Pick},
    clip, drag,
    draw::ic,
    files::{self, When},
    history::{Item, Kind},
    i18n::{fill, tr},
    msg::{self, Act, Fail, Msg, Shot},
    ocr,
    pic::{self, Bgra},
    print,
    record::{self, Trouble, video::Target},
    screen,
    share::{self, News, Why},
    stage::{
        Do,
        over::{self, Open},
    },
    sys,
};
use plume_ui::{Cx, Pt, icons, window::Window};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

/// Work that must not stop the windows.
fn work(f: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || {
        pic::init_thread();
        f();
    });
}

/// Writes a picture in a folder, under the name of its moment: the file and its size. None: it could not be done there.
fn put(dir: &Path, now: When, pic: &Bgra, how: pic::Format) -> Option<(PathBuf, u64)> {
    let bytes = pic::encode(pic, how)?;
    let file = files::write_new(dir, &files::name_for(now), how.ext(), &bytes).ok()?;
    Some((file, bytes.len() as u64))
}

/// A small picture for the history, as a PNG.
fn thumb(b: &Bgra) -> Vec<u8> {
    pic::smaller(b, pic::THUMB).and_then(|t| pic::encode(&t, pic::Format::Png)).unwrap_or_default()
}

impl App {
    // ---- asking for a capture ----

    pub fn ask(&mut self, a: Ask, since: Instant, cx: &mut Cx) {
        match a {
            Ask::Open => {
                self.show(None, cx);
                if !self.set.asked {
                    self.first_question();
                }
            }
            Ask::Page(p) => {
                let p = match p.as_str() {
                    "history" => Page::History,
                    "settings" => Page::Settings,
                    _ => Page::Home,
                };
                self.show(Some(p), cx);
            }
            Ask::Capture { goal, pick, delay } => {
                // (the same key ends the recording it started)
                if goal == Goal::Record && self.going.is_some() {
                    self.press(Act::Stop, cx);
                    return;
                }
                self.capture(goal, pick, None, delay, since, cx);
            }
            Ask::Again { delay } => {
                let last = self.set.last.map(|r| r.intersect(&screen::bounds(&screen::monitors()))).filter(|r| !r.is_empty());
                self.capture(Goal::Picture, Pick::Area, last, delay, since, cx);
            }
            Ask::Stop => self.press(Act::Stop, cx),
            Ask::Edit(f) => self.edit_file(Path::new(&f), None, cx),
            Ask::Pin(f) => match pic::load(Path::new(&f)) {
                Some(b) => self.pin(Shot { pic: Arc::new(b), ..Default::default() }, cx),
                None => self.complain(tr("This file cannot be opened"), &f),
            },
            Ask::Background => {}
            Ask::Quit => self.quit(cx),
        }
    }

    /// The screen is frozen, or will be in a few seconds.
    fn capturing(&self) -> bool {
        over::is_open() || self.counting.as_ref().is_some_and(alive)
    }

    /// The window that marks up which asked for this, when it is still there.
    fn editor(&self, hwnd: isize) -> Option<Window> {
        self.others.iter().copied().filter(alive).find(|w| w.hwnd.0 as isize == hwnd)
    }

    fn capture(&mut self, goal: Goal, pick: Pick, area: Option<Px>, delay: Option<u32>, since: Instant, cx: &mut Cx) {
        if self.capturing() {
            return;
        }
        self.menu = None;
        // the window gives way when the capture was asked from it
        let from_here = delay.is_none();
        let secs = delay.unwrap_or(self.set.delay);
        if from_here && sys::visible(self.win.hwnd) {
            self.away = true;
            self.stop_typing();
            sys::cloak(self.win.hwnd, true);
            sys::show(self.win.hwnd, false);
        }
        if secs > 0 {
            let (x, y) = screen::cursor_pos();
            let ms = screen::monitors();
            let Some(m) = ms.iter().find(|m| m.rect.contains(x, y)).or(ms.first()).copied() else { return };
            self.counting = bar::count(&self.gfx, &m, secs, move |ok| {
                msg::post(if ok { Msg::Freeze { goal, pick, area } } else { Msg::Back });
            });
            return;
        }
        let gone = self.away;
        let (gfx, o) = (self.gfx.clone(), self.over(goal, pick, area, since));
        cx.after(move |_| {
            if gone {
                screen::settle();
            }
            if !over::open(&gfx, o) {
                msg::post(Msg::Failed(Fail::Screen));
            }
        });
    }

    fn over(&self, goal: Goal, pick: Pick, area: Option<Px>, since: Instant) -> Open {
        Open {
            goal,
            pick,
            area,
            pointer: self.set.pointer && goal == Goal::Picture,
            color: self.set.ink,
            thick: self.set.thick,
            options: [self.set.sound, self.set.mic, self.set.video_pointer],
            actions: self.actions(true),
            form: self.set.color.clone(),
            hint: self.history.items.len() < 5 || goal == Goal::Color,
            theme: self.theme.clone(),
            since,
        }
    }

    /// The buttons under the area: those of what is there on this PC.
    pub fn actions(&self, on_screen: bool) -> Vec<Tools> {
        let mut v = vec![Tools::Copy, Tools::Save];
        if self.can_share() {
            v.push(Tools::Share);
        }
        v.extend([Tools::Pin, Tools::Read]);
        // (one recording at a time)
        if on_screen && self.going.is_none() {
            v.push(Tools::Record);
        }
        if sys::sibling("plume-create.exe").is_some() {
            v.push(Tools::Create);
        }
        if sys::sibling("plume-drop.exe").is_some() {
            v.push(Tools::Drop);
        }
        v.extend([Tools::Print, Tools::Drag, Tools::Close]);
        v
    }

    pub fn can_share(&self) -> bool {
        self.set.share && share::base().is_some()
    }

    // ---- what comes back ----

    pub fn hear(&mut self, m: Msg, cx: &mut Cx) {
        match m {
            Msg::Ask(a) => self.ask(a, Instant::now(), cx),
            Msg::Freeze { goal, pick, area } => {
                let (gfx, o) = (self.gfx.clone(), self.over(goal, pick, area, Instant::now()));
                cx.after(move |_| {
                    screen::settle();
                    if !over::open(&gfx, o) {
                        msg::post(Msg::Failed(Fail::Screen));
                    }
                });
            }
            Msg::Back => self.come_back(cx),
            Msg::Ended { ink, thick, options } => {
                let (ink, thick) = (ink & 0xffffff, thick.clamp(1.0, 40.0));
                let now = [self.set.sound, self.set.mic, self.set.video_pointer];
                if (ink, thick, options) != (self.set.ink, self.set.thick, now) {
                    (self.set.ink, self.set.thick) = (ink, thick);
                    [self.set.sound, self.set.mic, self.set.video_pointer] = options;
                    self.save();
                }
                self.come_back(cx);
            }
            Msg::Did(d, shot) => self.did(d, shot, cx),
            Msg::Color(rgb) => {
                let code = crate::colors::written(rgb, &self.set.color);
                if clip::text(self.win.hwnd, &code) {
                    self.say(fill(tr("{} copied"), &[&code]), cx);
                } else {
                    self.hear(Msg::Failed(Fail::Clipboard), cx);
                }
            }
            Msg::Ready(r, said) => {
                if !clip::picture(self.win.hwnd, &r) {
                    self.hear(Msg::Failed(Fail::Clipboard), cx);
                } else if said {
                    self.say(tr("Copied"), cx);
                }
            }
            Msg::Kept { item, thumb, why } => self.kept(item, thumb, why, cx),
            Msg::Rewrite(id, file, mut shot) => {
                // (the capture may have left the history meanwhile: the picture is then a new one)
                let Some(i) = self.history.get(id).filter(|i| i.file == file) else {
                    self.keep(shot, false, false, None);
                    self.complain(tr("This file is no longer there"), tr("The capture is kept in the history."));
                    return;
                };
                (shot.title, shot.app) = (i.title.clone(), i.app.clone());
                let how = pic::Format::of(&file, self.set.quality);
                work(move || {
                    let bytes = pic::encode(&shot.pic, how);
                    msg::post(match bytes.filter(|b| files::write_whole(&file, b).is_ok()) {
                        Some(b) => Msg::Again { id, w: shot.pic.w, h: shot.pic.h, size: b.len() as u64, thumb: thumb(&shot.pic) },
                        None => Msg::Unsaved { shot, failed: true },
                    });
                });
            }
            Msg::Written { editor: (hwnd, n), ok } => {
                if let Some(w) = self.editor(hwnd) {
                    cx.after(move |_| {
                        w.with(|h, cx| {
                            if let Some(e) = h.as_any().downcast_mut::<editor::Editor>() {
                                e.written(n, ok, cx);
                            }
                        });
                    });
                }
            }
            Msg::Unsaved { mut shot, failed } => match shot.editor.take() {
                // (the editor still holds it, or was closed and the person chose no file)
                Some(editor) if !failed || self.editor(editor.0).is_some() => {
                    self.hear(Msg::Written { editor, ok: false }, cx);
                    if failed {
                        self.hear(Msg::Failed(Fail::Save), cx);
                    }
                }
                _ => self.keep(shot, false, failed, None),
            },
            Msg::Again { id, w, h, size, thumb } => {
                let _ = files::write_whole(&self.history.thumb(id), &thumb);
                self.thumbs.remove(&id);
                if let Some(i) = self.history.get_mut(id) {
                    (i.w, i.h, i.size) = (w, h, size);
                }
                self.history.save();
                self.say(tr("Capture updated"), cx);
                cx.repaint();
            }
            Msg::Failed(f) => {
                self.come_back(cx);
                let folder = tr("Check that the folder of the settings exists and that the disk is not full.");
                let (title, words) = match f {
                    Fail::Screen => {
                        (tr("Windows gave no picture of the screen"), tr("This happens on a locked or protected screen. Try again once it is back."))
                    }
                    Fail::Picture => (tr("The picture could not be made"), tr("Not enough memory. Try a smaller area.")),
                    Fail::Clipboard => (tr("Not copied"), tr("Another app is holding the clipboard. Try again.")),
                    Fail::Save => (tr("Not saved"), folder),
                    Fail::Folder => {
                        self.complain(tr("Not saved"), &format!("{folder} {}", tr("The capture is kept in the history.")));
                        return;
                    }
                    Fail::Open => (tr("The app could not be opened"), ""),
                    Fail::Print => (tr("Not printed"), tr("The printer refused the picture.")),
                };
                self.complain(title, words);
            }
            Msg::Read(r) => self.was_read(r, cx),
            Msg::Recorded(d, title, app) => self.recorded(d, title, app, cx),
            Msg::Rescued(list) => {
                let n = list.len();
                let first = list.first().and_then(|d| d.file.clone());
                for d in list {
                    self.add_video(&d, String::new(), String::new());
                }
                if let Some(f) = first {
                    self.show_card(Card {
                        title: tr("A recording was saved").into(),
                        words: fill(tr("The PC or Plume Snap had stopped before the end. Videos saved: {}."), &[&n.to_string()]),
                        choices: vec![choice(tr("Show in folder"), Act::ShowFile(f))],
                        ..Default::default()
                    });
                }
                cx.repaint();
            }
            Msg::Share(n) => self.shared(n, cx),
            Msg::Do(a) => self.press(a, cx),
        }
    }

    /// After the first question: a key that is gone at the next start would be a surprise.
    fn offer_autostart(&mut self) {
        if self.autostart {
            return;
        }
        self.show_card(Card {
            title: tr("Ready: Plume Snap waits near the clock").into(),
            words: tr("Its key works as long as it is there. Start it with Windows, so that it always answers?").into(),
            choices: vec![choice(tr("Not now"), Act::Dismiss), main_choice(tr("Start with Windows"), Act::Autostart)],
            ..Default::default()
        });
    }

    fn come_back(&mut self, cx: &mut Cx) {
        if std::mem::take(&mut self.away) {
            cx.after(|w| {
                sys::cloak(w.hwnd, false);
                sys::show(w.hwnd, true);
            });
        }
    }

    fn did(&mut self, d: Do, shot: Shot, cx: &mut Cx) {
        if !shot.area.is_empty() {
            self.set.last = Some(shot.area);
            self.save();
        }
        match d {
            Do::Copy => {
                self.copy(shot.pic.clone(), false);
                self.keep(shot, self.set.auto_save, false, Some(d));
            }
            Do::Save => {
                if self.set.auto_copy {
                    self.copy(shot.pic.clone(), false);
                }
                self.keep(shot, true, false, Some(d));
            }
            Do::SaveAs => {
                let dir = self.set.save_dir();
                let how = self.set.picture_format();
                let quality = self.set.quality;
                cx.after(move |w| {
                    let kinds = [("PNG", "*.png"), ("JPEG", "*.jpg;*.jpeg")];
                    let name = files::name_for(When::now());
                    let Some(to) = plume_ui::dialogs::save_as_in(w.hwnd, tr("Save the capture"), &name, how.ext(), &kinds, Some(&dir)) else {
                        msg::post(Msg::Unsaved { shot, failed: false });
                        return;
                    };
                    work(move || {
                        if !pic::encode(&shot.pic, pic::Format::of(&to, quality)).is_some_and(|b| files::write_whole(&to, &b).is_ok()) {
                            msg::post(Msg::Unsaved { shot, failed: true });
                            return;
                        }
                        if let Some(editor) = shot.editor {
                            msg::post(Msg::Written { editor, ok: true });
                        }
                        msg::post(Msg::Do(Act::Saved(to)));
                    });
                });
            }
            Do::Pin => {
                self.keep(shot.clone(), self.set.auto_save, false, None);
                self.pin(shot, cx);
            }
            Do::Read => work(move || msg::post(Msg::Read(ocr::read(&shot.pic)))),
            Do::Record => self.record(shot, cx),
            Do::Share | Do::Create | Do::Drop | Do::Drag => self.keep(shot, self.set.auto_save, false, Some(d)),
            Do::Print => {
                self.keep(shot.clone(), self.set.auto_save, false, None);
                cx.after(move |w| {
                    print::run(w.hwnd, shot.pic, |ok| {
                        if !ok {
                            msg::post(Msg::Failed(Fail::Print));
                        }
                    })
                });
            }
            Do::Color(_) | Do::Close => {}
        }
    }

    fn copy(&self, pic: Arc<Bgra>, said: bool) {
        work(move || {
            msg::post(match clip::ready(&pic) {
                Some(r) => Msg::Ready(Box::new(r), said),
                None => Msg::Failed(Fail::Picture),
            });
        });
    }

    /// Writes a capture: in the person's folder (`saved`), else among the app's own. When that folder refuses it, or
    /// another place already did (`refused`), it is among the app's own, and this is said: nothing else holds it.
    fn keep(&self, shot: Shot, saved: bool, refused: bool, why: Option<Do>) {
        let (dir, how) = (self.set.save_dir(), self.set.picture_format());
        let own = self.history.captures();
        work(move || {
            let now = When::now();
            let there = if saved { put(&dir, now, &shot.pic, how) } else { None };
            if let Some(editor) = shot.editor {
                // (its window still holds it, unless it was closed meanwhile)
                if there.is_none() {
                    msg::post(Msg::Unsaved { shot, failed: true });
                    return;
                }
                msg::post(Msg::Written { editor, ok: true });
            }
            let refused = refused || saved && there.is_none();
            let saved = there.is_some();
            let Some((file, size)) = there.or_else(|| put(&own, now, &shot.pic, pic::Format::Png)) else {
                msg::post(Msg::Failed(Fail::Save));
                return;
            };
            if refused {
                msg::post(Msg::Failed(Fail::Folder));
            }
            // (nothing says "saved" or "copied" over it)
            let why = why.filter(|w| !(refused && matches!(w, Do::Save | Do::Copy)));
            let item = Item { file, w: shot.pic.w, h: shot.pic.h, title: shot.title, app: shot.app, at: now.code(), saved, size, ..Default::default() };
            msg::post(Msg::Kept { item, thumb: thumb(&shot.pic), why });
        });
    }

    fn kept(&mut self, item: Item, thumb: Vec<u8>, why: Option<Do>, cx: &mut Cx) {
        let (file, saved) = (item.file.clone(), item.saved);
        let id = self.history.add(item);
        let _ = files::write_whole(&self.history.thumb(id), &thumb);
        self.history.trim(self.set.limit_mb);
        self.history.save();
        cx.repaint();
        match why {
            Some(Do::Share) => self.share(id, false),
            Some(Do::Create) => self.open_item_in("plume-create.exe", id, cx),
            Some(Do::Drop) => self.press(Act::DropFile(file), cx),
            Some(Do::Drag) => cx.after(move |w| {
                drag::out(w.hwnd, &file);
            }),
            Some(Do::Copy | Do::Save) if self.set.preview => self.preview(id, &thumb),
            Some(Do::Save) if self.set.notice && saved => self.press(Act::Saved(file), cx),
            _ => {}
        }
    }

    /// The small preview: everything that can still be done with the capture.
    fn preview(&mut self, id: u64, thumb: &[u8]) {
        let Some(i) = self.history.get(id) else { return };
        let mut choices = vec![
            icon_choice(&icons::COPY, tr("Copy"), Act::CopyItem(id)),
            icon_choice(&ic::PEN, tr("Draw on it"), Act::Edit(id)),
            icon_choice(&icons::PIN, tr("Pin on the screen"), Act::PinItem(id)),
            icon_choice(&ic::READ, tr("Read the text"), Act::ReadItem(id)),
        ];
        if self.can_share() {
            choices.push(icon_choice(&ic::SHARE, tr("Share with a link"), Act::ShareItem(id)));
        }
        choices.push(icon_choice(&icons::FOLDER, tr("Show in folder"), Act::ShowFile(i.file.clone())));
        choices.push(icon_choice(&icons::TRASH, tr("Delete"), Act::Bin(id)));
        let c = Card {
            title: if i.saved { tr("Saved") } else { tr("Copied") }.into(),
            words: format!("{} × {}", i.w, i.h),
            picture: pic::decode(thumb).map(Arc::new),
            file: Some(i.file.clone()),
            choices,
            secs: self.set.preview_secs,
            ..Default::default()
        };
        self.show_card(c);
    }

    fn pin(&mut self, shot: Shot, cx: &mut Cx) {
        self.pins.retain(alive);
        let gfx = self.gfx.clone();
        cx.after(move |w| {
            let p = pin::open(&gfx, shot);
            w.with(|h, _| {
                if let (Some(a), Some(p)) = (super::with_app(h), p) {
                    a.pins.push(p);
                }
            });
        });
    }

    fn was_read(&mut self, r: Result<String, ocr::Failure>, cx: &mut Cx) {
        match r {
            Ok(s) if s.trim().is_empty() => self.say(tr("No text was found in this area."), cx),
            Ok(s) => {
                if !clip::text(self.win.hwnd, &s) {
                    self.hear(Msg::Failed(Fail::Clipboard), cx);
                    return;
                }
                let mut few: String = s.lines().take(5).map(|l| l.chars().take(120).collect::<String>()).collect::<Vec<_>>().join("\n");
                if s.lines().count() > 5 {
                    few.push_str("\n…");
                }
                self.show_card(Card { title: tr("Text copied").into(), words: few, choices: vec![choice(tr("See the text"), Act::SeeText(s))], secs: 8, ..Default::default() });
            }
            Err(ocr::Failure::NoLanguage) => self.show_card(Card {
                title: tr("Windows cannot read text yet").into(),
                words: tr("No language with text recognition is installed on this PC. In the Windows settings, add a language with its “Optical character recognition” option, then try again.").into(),
                choices: vec![main_choice(tr("Open the Windows settings"), Act::Windows("ms-settings:regionlanguage"))],
                bad: true,
                ..Default::default()
            }),
            Err(ocr::Failure::Failed) => self.complain(tr("The text could not be read"), tr("Try a larger area, or a capture where the text is bigger.")),
        }
    }

    // ---- recording ----

    fn record(&mut self, shot: Shot, cx: &mut Cx) {
        if self.going.is_some() || shot.area.is_empty() {
            return;
        }
        let ms = screen::monitors();
        let Some(m) = screen::monitor_of(&ms, &shot.area).copied() else { return };
        // (a video shows one screen: the one with most of the area)
        let part = shot.area.intersect(&m.rect);
        let target = match shot.window {
            Some(hwnd) if hwnd != 0 => Target::Window { hwnd },
            _ => Target::Screen { handle: m.handle, part: part.offset(-m.rect.x, -m.rect.y) },
        };
        let sound = [self.set.sound, self.set.mic];
        let want = record::Want {
            target,
            size: (part.w as u32, part.h as u32),
            fps: self.set.fps,
            quality: self.set.video.clone(),
            pointer: self.set.video_pointer,
            sound: sound[0],
            mic: sound[1],
            work: self.dir.join("recording"),
            folder: self.set.save_dir(),
            name: files::name_for(When::now()),
        };
        // (the window that gave way stays out of the video: it comes back after it)
        self.away_for_video = std::mem::take(&mut self.away);
        let (gfx, theme) = (self.gfx.clone(), self.theme.clone());
        cx.after(move |w| {
            // the frame is there before the first picture
            let frame = bar::frame(&gfx, part, shot.window.filter(|h| *h != 0), m.scale);
            screen::settle();
            let (title, app) = (shot.title, shot.app);
            let ctl = record::start(want, move |d| msg::post(Msg::Recorded(d, title, app)));
            let b = bar::bar(&gfx, &theme, ctl.clone(), part, &m, frame, sound);
            w.with(|h, _| {
                if let Some(a) = super::with_app(h) {
                    a.going = Some(Going { ctl, windows: frame.into_iter().chain(b).collect() });
                }
            });
        });
    }

    fn add_video(&mut self, d: &record::Done, title: String, app: String) -> Option<u64> {
        let file = d.file.clone()?;
        let size = std::fs::metadata(&file).map_or(0, |m| m.len());
        let item = Item {
            file: file.clone(),
            kind: Kind::Video,
            w: d.size.0,
            h: d.size.1,
            title,
            app,
            at: When::now().code(),
            secs: d.secs,
            saved: true,
            size,
            ..Default::default()
        };
        let id = self.history.add(item);
        self.history.save();
        let to = self.history.thumb(id);
        work(move || {
            if let Some(b) = record::picture_of(&file, pic::THUMB) {
                let _ = files::write_whole(&to, &thumb(&b));
                msg::post(Msg::Do(Act::Dismiss));
            }
        });
        Some(id)
    }

    fn recorded(&mut self, d: record::Done, title: String, app: String, cx: &mut Cx) {
        if let Some(g) = self.going.take() {
            for w in g.windows.into_iter().filter(alive) {
                w.close();
            }
        }
        let trouble = d.trouble.map(|t| match t {
            Trouble::NoEncoder => tr("This edition of Windows has no video encoder. Install the “Media Feature Pack” from the optional features of Windows."),
            Trouble::NoPicture => tr("Windows gave no picture of this window or screen."),
            Trouble::NoSound => tr("The sound of the PC could not be recorded. Try without it."),
            Trouble::NoMic => tr("No microphone answered. Check that one is plugged in and that Windows lets desktop apps use it."),
            Trouble::DiskFull => tr("The disk is almost full."),
            Trouble::Gone => tr("The window was closed."),
            Trouble::Write => tr("The video could not be written to the disk."),
        });
        let cut = d.before.len();
        for b in &d.before {
            self.add_video(b, title.clone(), app.clone());
        }
        let id = self.add_video(&d, title, app);
        cx.repaint();
        if self.quitting.get() {
            cx.after(|w| w.close());
            return;
        }
        self.away |= std::mem::take(&mut self.away_for_video);
        // (another capture is being made: the window comes back after that one)
        if !self.capturing() {
            self.come_back(cx);
        }
        match (d.file, id) {
            (Some(file), Some(id)) => {
                let mut choices = vec![];
                if sys::sibling("plume-convert.exe").is_some() {
                    choices.push(choice(tr("Make a GIF"), Act::Convert(file.clone())));
                }
                if self.can_share() {
                    choices.push(choice(tr("Share"), Act::ShareItem(id)));
                }
                choices.push(choice(tr("Copy"), Act::CopyFile(file.clone())));
                choices.push(choice(tr("Show in folder"), Act::ShowFile(file.clone())));
                choices.push(main_choice(tr("Watch"), Act::OpenFile(file.clone())));
                let size = std::fs::metadata(&file).map_or(0, |m| m.len());
                let mut words = format!("{}   ·   {} × {}   ·   {}", crate::history::length(d.secs), d.size.0, d.size.1, files::size_text(size));
                if let Some(t) = trouble {
                    words = format!("{t} {}\n{words}", tr("What was recorded before is saved."));
                }
                if cut > 0 {
                    let how = tr("The recording was cut for a moment and went on by itself. It is in {} files.");
                    words = format!("{}\n{words}", fill(how, &[&(cut + 1).to_string()]));
                }
                self.show_card(Card { title: tr("Recording saved").into(), words, choices, file: Some(file), secs: 20, ..Default::default() });
            }
            _ => {
                if let Some(t) = trouble {
                    self.complain(tr("Nothing was recorded"), t);
                }
            }
        }
    }

    // ---- sharing ----

    /// Sends a capture of the history, after the explanation of the first time.
    pub fn share(&mut self, id: u64, lighter: bool) {
        if !self.can_share() || self.sending.is_some() {
            return;
        }
        if !self.set.share_known {
            self.show_card(Card {
                title: tr("Share with a link").into(),
                words: format!(
                    "{}\n\n{}",
                    tr("This file is sent to Plume's server, which gives you a link to paste anywhere. Anyone who has the link can see it."),
                    tr("It is erased after 7 days, and you can erase it before, from the history. No capture leaves this PC unless you press Share.")
                ),
                choices: vec![choice(tr("Cancel"), Act::Dismiss), main_choice(tr("Share it"), Act::ShareOk(id))],
                question: true,
                ..Default::default()
            });
            return;
        }
        let Some(i) = self.history.get(id) else { return };
        let s =
            share::Send { id, file: i.file.clone(), video: i.kind == Kind::Video, size: (i.w, i.h), secs: i.secs, lighter, work: self.dir.join("recording") };
        self.sending = Some(Sending { id, stop: share::send(s), asked: Instant::now() });
        self.show_card(Card {
            title: if lighter { tr("Making it lighter, then sending…") } else { tr("Sending…") }.into(),
            progress: Some(-1.0),
            choices: vec![choice(tr("Cancel"), Act::CancelShare)],
            ..Default::default()
        });
    }

    fn shared(&mut self, n: News, cx: &mut Cx) {
        match n {
            News::Going(id, p) => {
                // (twenty times a second is enough for a bar)
                let Some(s) = self.sending.as_mut().filter(|s| s.id == id) else { return };
                if p < 1.0 && s.asked.elapsed().as_millis() < 50 {
                    return;
                }
                s.asked = Instant::now();
                if let Some(w) = self.card.filter(alive) {
                    cx.after(move |_| card::progress(&w, p));
                }
            }
            News::Done { id, url, key, end } => {
                self.sending = None;
                let kept = share::seal(&key);
                if let Some(i) = self.history.get_mut(id) {
                    (i.link, i.link_end, i.link_key) = (url.clone(), end, kept.unwrap_or_default());
                }
                self.history.save();
                let copied = clip::text(self.win.hwnd, &url);
                let days = share::days_left(end, share::now()).max(1).to_string();
                self.show_card(Card {
                    title: if copied {
                        fill(tr("Link copied, available for {} days"), &[&days])
                    } else {
                        fill(tr("Link ready, available for {} days"), &[&days])
                    },
                    words: url.clone(),
                    choices: vec![choice(tr("Erase it"), Act::Unshare(id)), main_choice(tr("Open"), Act::OpenLink(url))],
                    secs: 12,
                    ..Default::default()
                });
                cx.repaint();
            }
            News::Failed(id, w) => {
                self.sending = None;
                if let Why::TooBig(size, limit) = w {
                    let mut choices = vec![choice(tr("Cancel"), Act::Dismiss)];
                    if let Some(f) = self.history.get(id).map(|i| i.file.clone()).filter(|_| sys::sibling("plume-drop.exe").is_some()) {
                        choices.push(choice(tr("Send with Plume Drop"), Act::DropFile(f)));
                    }
                    choices.push(main_choice(tr("Send a lighter version"), Act::Lighter(id)));
                    self.show_card(Card {
                        title: tr("Too large to share").into(),
                        words: fill(tr("This file takes {}, and a link takes at most {}."), &[&files::size_text(size), &files::size_text(limit)]),
                        choices,
                        bad: true,
                        ..Default::default()
                    });
                    return;
                }
                let words = why_not(w);
                self.complain(tr("Not shared"), words);
            }
            News::Erased(id) => {
                if let Some(i) = self.history.get_mut(id) {
                    (i.link, i.link_end, i.link_key) = Default::default();
                }
                self.history.save();
                self.say(tr("The link no longer works: the file is erased from the server."), cx);
            }
            News::NotErased(_, w) => self.complain(tr("Not erased"), why_not(w)),
        }
    }

    // ---- the buttons ----

    pub fn press(&mut self, a: Act, cx: &mut Cx) {
        match a {
            Act::Dismiss => cx.repaint(),
            Act::Saved(f) => {
                if !self.set.notice {
                    return;
                }
                let dir = f.parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.show_card(Card {
                    title: fill(tr("Saved in “{}”"), &[&dir]),
                    choices: vec![choice(tr("Show in folder"), Act::ShowFile(f))],
                    secs: 4,
                    ..Default::default()
                });
            }
            Act::ShowFile(f) => {
                if f.exists() {
                    plume_ui::folder::show(&f);
                } else {
                    self.complain(tr("This file is no longer there"), &f.display().to_string());
                }
            }
            Act::OpenFile(f) => {
                if !self.win.open(&f.display().to_string()) {
                    self.hear(Msg::Failed(Fail::Open), cx);
                }
            }
            Act::CopyFile(f) => {
                let ok = clip::file(self.win.hwnd, &f);
                self.say(if ok { tr("Copied") } else { tr("Not copied") }, cx);
            }
            Act::CopyText(s) => {
                let ok = clip::text(self.win.hwnd, &s);
                self.say(if ok { tr("Copied") } else { tr("Not copied") }, cx);
            }
            Act::OpenLink(u) => {
                // (only a link of the server, checked when it came)
                if u.starts_with("https://") || cfg!(feature = "test-hook") {
                    self.win.open(&u);
                }
            }
            Act::Edit(id) => {
                if let Some(i) = self.history.get(id) {
                    let f = i.file.clone();
                    self.edit_file(&f, Some(id), cx);
                }
            }
            Act::PinItem(id) => match self.picture(id) {
                Some(b) => {
                    let title = self.history.get(id).map(|i| i.title.clone()).unwrap_or_default();
                    self.pin(Shot { pic: Arc::new(b), title, ..Default::default() }, cx);
                }
                None => self.missing(id),
            },
            Act::ReadItem(id) => match self.picture(id) {
                Some(b) => work(move || msg::post(Msg::Read(ocr::read(&b)))),
                None => self.missing(id),
            },
            Act::CopyItem(id) => {
                let Some(i) = self.history.get(id) else { return };
                if i.kind == Kind::Video {
                    let f = i.file.clone();
                    self.press(Act::CopyFile(f), cx);
                    return;
                }
                match self.picture(id) {
                    Some(b) => self.copy(Arc::new(b), true),
                    None => self.missing(id),
                }
            }
            Act::ShareItem(id) => self.share(id, false),
            Act::ShareOk(id) => {
                self.set.share_known = true;
                self.save();
                self.share(id, false);
            }
            Act::Lighter(id) => self.share(id, true),
            Act::CancelShare => {
                if let Some(s) = self.sending.take() {
                    s.stop.store(true, std::sync::atomic::Ordering::Relaxed);
                    self.say(tr("Not shared"), cx);
                }
            }
            Act::Unshare(id) => {
                let Some(i) = self.history.get(id).filter(|i| !i.link.is_empty()) else { return };
                match share::unseal(&i.link_key) {
                    Some(k) => share::forget(id, i.link.clone(), k),
                    None => self.complain(tr("Not erased"), tr("The key of this link is not readable on this PC. The file goes by itself after 7 days.")),
                }
            }
            Act::Bin(id) => self.bin(id, cx),
            Act::Convert(f) => self.open_in("plume-convert.exe", &f, cx),
            Act::DropFile(f) => self.open_in("plume-drop.exe", &f, cx),
            Act::SeeText(s) => {
                let (gfx, theme) = (self.gfx.clone(), self.theme.clone());
                self.others.retain(alive);
                cx.after(move |w| {
                    let r = read::open(&gfx, &theme, s);
                    w.with(|h, _| {
                        if let (Some(a), Some(r)) = (super::with_app(h), r) {
                            a.others.push(r);
                        }
                    });
                });
            }
            Act::TakeKey => {
                self.set.asked = true;
                self.take_print(true);
                sys::tray_add(self.win.hwnd, &self.tray_tip());
                if !self.print_ok {
                    self.complain(
                        tr("Print Screen is held by another app"),
                        tr("Close that app or free the key in its settings. Meanwhile the other shortcut works."),
                    );
                } else {
                    self.offer_autostart();
                }
            }
            Act::OtherKey => {
                self.set.asked = true;
                self.save();
                self.offer_autostart();
            }
            Act::Autostart => {
                if sys::set_autostart(true) {
                    self.say(tr("Plume Snap will be there at the next start."), cx);
                } else {
                    self.complain(tr("Windows refused the change."), "");
                }
                self.autostart = sys::autostart();
                cx.repaint();
            }
            Act::Stop => {
                if let Some(g) = &self.going {
                    g.ctl.stop();
                }
            }
            Act::Discard => {
                if let Some(g) = &self.going {
                    g.ctl.discard();
                }
            }
            Act::Windows(page) => {
                self.win.open(page);
            }
        }
    }

    // ---- the history ----

    fn picture(&self, id: u64) -> Option<Bgra> {
        pic::load(&self.history.get(id)?.file)
    }

    fn missing(&mut self, id: u64) {
        let f = self.history.get(id).map(|i| i.file.display().to_string()).unwrap_or_default();
        self.complain(tr("This file is no longer there"), &f);
    }

    /// A click on a capture: a picture is drawn on again, a video is watched.
    pub fn open_item(&mut self, id: u64, cx: &mut Cx) {
        self.sel = Some(id);
        let Some(i) = self.history.get(id) else { return };
        let (video, f) = (i.kind == Kind::Video, i.file.clone());
        if !f.is_file() {
            self.missing(id);
        } else if video {
            self.press(Act::OpenFile(f), cx);
        } else {
            self.press(Act::Edit(id), cx);
        }
    }

    pub fn edit_file(&mut self, f: &Path, id: Option<u64>, cx: &mut Cx) {
        let Some(pic) = pic::load(f) else {
            self.complain(tr("This file cannot be opened"), &f.display().to_string());
            return;
        };
        let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let o = editor::Open { pic, name, item: id.map(|id| (id, f.to_path_buf())), color: self.set.ink, thick: self.set.thick, actions: self.actions(false) };
        let (gfx, theme) = (self.gfx.clone(), self.theme.clone());
        self.others.retain(alive);
        cx.after(move |w| {
            let e = editor::open(&gfx, &theme, o);
            w.with(|h, _| {
                if let (Some(a), Some(e)) = (super::with_app(h), e) {
                    a.others.push(e);
                }
            });
        });
    }

    fn open_in(&mut self, exe: &str, f: &Path, cx: &mut Cx) {
        if !sys::sibling(exe).is_some_and(|e| sys::open_in(&e, f)) {
            self.hear(Msg::Failed(Fail::Open), cx);
        }
    }

    pub fn open_item_in(&mut self, exe: &str, id: u64, cx: &mut Cx) {
        if let Some(f) = self.history.get(id).map(|i| i.file.clone()) {
            self.open_in(exe, &f, cx);
        }
    }

    pub fn save_item_as(&mut self, id: u64, cx: &mut Cx) {
        let Some(i) = self.history.get(id) else { return };
        let from = i.file.clone();
        let ext = from.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
        let name = from.file_stem().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
        let (dir, quality, video) = (self.set.save_dir(), self.set.quality, i.kind == Kind::Video);
        cx.after(move |w| {
            let kinds: &[(&str, &str)] = if video { &[("MP4", "*.mp4")] } else { &[("PNG", "*.png"), ("JPEG", "*.jpg;*.jpeg")] };
            if let Some(to) = plume_ui::dialogs::save_as_in(w.hwnd, tr("Save the capture"), &name, &ext, kinds, Some(&dir)) {
                work(move || {
                    let same = to.extension().map(|e| e.to_ascii_lowercase()) == from.extension().map(|e| e.to_ascii_lowercase());
                    let ok = if video || same {
                        std::fs::copy(&from, &to).is_ok()
                    } else {
                        pic::load(&from).and_then(|b| pic::encode(&b, pic::Format::of(&to, quality))).is_some_and(|b| files::write_whole(&to, &b).is_ok())
                    };
                    msg::post(if ok { Msg::Do(Act::Saved(to)) } else { Msg::Failed(Fail::Save) });
                });
            }
        });
    }

    /// To the Recycle Bin. A shared one keeps its link until it is erased: this is said first.
    fn bin(&mut self, id: u64, cx: &mut Cx) {
        let Some(i) = self.history.get(id) else { return };
        let (f, link) = (i.file.clone(), i.link.clone());
        if !link.is_empty() && share::days_left(i.link_end, share::now()) > 0 && share::base().is_some() {
            self.show_card(Card {
                title: tr("This capture is shared").into(),
                words: tr("Erase its link first: once it is out of the history, only the 7 days would end it.").into(),
                choices: vec![choice(tr("Cancel"), Act::Dismiss), main_choice(tr("Erase the link"), Act::Unshare(id))],
                question: true,
                ..Default::default()
            });
            return;
        }
        if f.exists() && !files::to_bin(&[f]).is_empty() {
            self.complain(tr("Not deleted"), tr("The file is in use, or its folder refuses it."));
            return;
        }
        if self.sel == Some(id) {
            let list = self.found();
            let at = list.iter().position(|x| *x == id).unwrap_or(0);
            self.sel = list.get(at + 1).or(at.checked_sub(1).and_then(|i| list.get(i))).copied();
        }
        self.history.remove(id);
        self.history.save();
        self.say(tr("In the Recycle Bin"), cx);
        cx.repaint();
    }

    pub fn item_menu(&mut self, id: u64, at: Pt) {
        let Some(i) = self.history.get(id) else { return };
        let l = |label: &str, icon, keys, act| Some(Line { label: label.into(), icon: Some(icon), keys, danger: false, ticked: false, act });
        let act = |label: &str, icon, keys, a| l(label, icon, keys, Pickable::Do(a));
        let f = i.file.clone();
        let mut v = vec![];
        if i.kind == Kind::Video {
            v.push(act(tr("Watch"), &ic::PLAY, "", Act::OpenFile(f.clone())));
            v.push(act(tr("Copy"), &icons::COPY, "Ctrl+C", Act::CopyItem(id)));
            v.push(l(tr("Save as…"), &ic::SAVE, "", Pickable::SaveAs(id)));
            if sys::sibling("plume-convert.exe").is_some() {
                v.push(act(tr("Make a GIF"), &ic::FILM, "", Act::Convert(f.clone())));
            }
        } else {
            v.push(act(tr("Draw on it"), &ic::PEN, "Enter", Act::Edit(id)));
            v.push(act(tr("Copy"), &icons::COPY, "Ctrl+C", Act::CopyItem(id)));
            v.push(l(tr("Save as…"), &ic::SAVE, "", Pickable::SaveAs(id)));
            v.push(act(tr("Pin on the screen"), &icons::PIN, "", Act::PinItem(id)));
            v.push(act(tr("Read the text"), &ic::READ, "", Act::ReadItem(id)));
            if sys::sibling("plume-create.exe").is_some() {
                v.push(l(tr("Open in Plume Create"), &ic::OPEN, "", Pickable::Create(id)));
            }
        }
        if !i.link.is_empty() && share::days_left(i.link_end, share::now()) > 0 {
            v.push(None);
            v.push(act(tr("Copy the link"), &ic::SHARE, "", Act::CopyText(i.link.clone())));
            v.push(act(tr("Erase the link now"), &icons::CLOSE, "", Act::Unshare(id)));
        } else if self.can_share() {
            v.push(None);
            v.push(act(tr("Share with a link"), &ic::SHARE, "", Act::ShareItem(id)));
        }
        if sys::sibling("plume-drop.exe").is_some() {
            v.push(act(tr("Send with Plume Drop"), &ic::DROP, "", Act::DropFile(f.clone())));
        }
        v.push(None);
        v.push(act(tr("Show in folder"), &icons::FOLDER, "", Act::ShowFile(f)));
        let mut del = act(tr("Delete"), &icons::TRASH, "Del", Act::Bin(id));
        if let Some(d) = &mut del {
            d.danger = true;
        }
        v.push(del);
        self.menu = Some(Menu { at, lines: v, hot: None });
    }

    pub fn delay_index(&self) -> usize {
        DELAYS.iter().position(|d| *d == self.set.delay).unwrap_or(0)
    }
}

fn why_not(w: Why) -> &'static str {
    match w {
        Why::Offline => tr("Plume's server does not answer. Check your connection and try again."),
        Why::Rate => tr("Many files were sent in a short time. Try again in a little while."),
        Why::Full => tr("The server has no more room for now. Try again tomorrow."),
        Why::Closed => tr("Sharing is stopped for now on Plume's server."),
        Why::Gone => tr("This link was already erased."),
        Why::Type => tr("The server does not take this kind of file."),
        Why::TooBig(..) => tr("Too large to share"),
        Why::File => tr("The file cannot be read any more."),
        Why::Server => tr("The server answered something unexpected. Try again later."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two captures made in the same second, each written by its own thread: two files, each whole.
    #[test]
    fn captures_of_the_same_second_are_all_kept() {
        let d = std::env::temp_dir().join(format!("plume-snap-test-second-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let now = When { y: 2026, mo: 12, d: 3, h: 4, mi: 5, s: 6 };
        let mut files: Vec<PathBuf> = std::thread::scope(|s| {
            let all: Vec<_> = (1..=6u8)
                .map(|n| {
                    let d = &d;
                    s.spawn(move || {
                        pic::init_thread();
                        let (file, _) = put(d, now, &Bgra::filled(900, 700, [n; 3]), pic::Format::Png).unwrap();
                        assert_eq!(pic::load(&file).and_then(|b| b.at(5, 5)), Some((n, n, n)), "its own picture");
                        file
                    })
                })
                .collect();
            all.into_iter().map(|t| t.join().unwrap()).collect()
        });
        files.sort();
        files.dedup();
        assert_eq!(files.len(), 6);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 6, "nothing else is left there");
        let _ = std::fs::remove_dir_all(&d);
    }
}
