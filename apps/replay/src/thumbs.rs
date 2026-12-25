//! The small pictures of the clips: one for the library, a line of them under the player. A worker makes them, they are
//! kept on the disk, and only those being shown stay in memory.
//!
//! Each image of the window says which pictures it wanted and did not have ([`Thumbs::drawn`]): that list is the whole
//! work there is, in that order. What is no longer on the screen is not in it, so scrolling fast costs nothing. The
//! worker goes after everything else (a game may be running) and lets the graphics card go as soon as it has a rest.

use crate::{
    draw::{self, ic},
    engine::{clock::SECOND, mf},
    files, mp4read, msg,
    pix::{self, Pix},
    video::{self, Film, Gpu, Hold},
};
use plume_ui::{Canvas, Color, Rect, rect};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc, Condvar, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, SystemTime},
};
use windows::Win32::Graphics::Direct2D::{Common::D2D_RECT_U, *};

/// The size of a card's picture (at most: a clip of another shape is smaller on one side).
const CARD: (u32, u32) = (480, 270);
/// A line has as many pictures as this, at regular times, whatever its width: the nearest ones are drawn. They are kept
/// in one file, side by side, so many in a row.
const LINE: usize = 32;
const ROW: usize = 8;
const TALL: u32 = 108;
/// Pictures that stay a while after they left the screen: coming back a little costs nothing.
const SPARE: usize = 24;
/// On the disk: the lines of the last clips opened, and all together.
const LINES: usize = 30;
const MOST: u64 = 200 * 1024 * 1024;
/// A picture nobody looked at for so long is that of a clip that is gone (else it is made again).
const OLD: Duration = Duration::from_secs(60 * 86_400);

/// A picture the worker made: for [`Thumbs::heard`].
pub struct Made {
    pub path: PathBuf,
    /// The number of the work it comes from.
    n: u64,
    what: What,
    /// Its file, once it is known.
    file: Option<PathBuf>,
}

enum What {
    Card(Pix),
    /// The line of a clip: the size of each picture, then each one, or all of them at once in one large picture.
    Line(u32),
    One(usize, Pix),
    All(Pix),
    /// Every picture of the line was told.
    End,
    /// It cannot be made (a line, or a card).
    Never(bool),
}

/// What the window has of a clip.
enum Have {
    Asked,
    Never,
    /// Just made: it goes to the graphics card at the next image.
    New(Pix),
    Card(ID2D1Bitmap),
}

struct Card {
    have: Have,
    /// The last image it was drawn in.
    seen: u64,
    file: Option<PathBuf>,
}

/// The line of pictures under the player: there is only one at a time.
struct Line {
    path: PathBuf,
    all: Option<ID2D1Bitmap>,
    new: Vec<(usize, Pix)>,
    whole: Option<Pix>,
    /// How wide each picture is (0: not known yet), and which are there.
    wide: u32,
    got: [bool; LINE],
    done: bool,
    never: bool,
    seen: u64,
    file: Option<PathBuf>,
}

/// Something the window waits for.
#[derive(Clone, Debug, PartialEq)]
struct Wish {
    path: PathBuf,
    /// The pictures of its line that are drawn, for these come first (None: its card).
    line: Option<Vec<usize>>,
}

impl Wish {
    fn same(&self, o: &Wish) -> bool {
        self.path == o.path && self.line.is_some() == o.line.is_some()
    }
}

/// A wish the worker took.
struct Given {
    n: u64,
    wish: Wish,
    /// The file of the picture, once it is known.
    file: Option<PathBuf>,
}

/// What is to be made, the first one first.
#[derive(Default)]
struct List {
    wishes: Vec<Wish>,
    /// Being made, or made and not yet heard of by the window.
    given: Vec<Given>,
    quit: bool,
}

impl List {
    /// What the window misses now. What it no longer asks for is forgotten.
    fn want(&mut self, mut now: Vec<Wish>) {
        // (a line that is no longer shown is not worth finishing)
        self.given.retain(|g| g.wish.line.is_none() || now.iter().any(|w| w.same(&g.wish)));
        now.retain(|w| !self.given.iter().any(|g| g.wish.same(w)));
        self.wishes = now;
    }

    /// The next one, and the number of this work: what comes from one that was given up never passes for another's, even
    /// of the same clip, or of another worker.
    fn take(&mut self) -> Option<(u64, Wish)> {
        static COUNT: AtomicU64 = AtomicU64::new(1);
        if self.wishes.is_empty() {
            return None;
        }
        let (n, wish) = (COUNT.fetch_add(1, Relaxed), self.wishes.remove(0));
        self.given.push(Given { n, wish: wish.clone(), file: None });
        Some((n, wish))
    }

    /// Somebody still waits for it.
    fn wanted(&self, n: u64) -> bool {
        self.given.iter().any(|g| g.n == n)
    }

    /// The window has it. False: it does not want it any more.
    fn heard(&mut self, n: u64, over: bool) -> bool {
        let known = self.wanted(n);
        if over {
            self.given.retain(|g| g.n != n);
        }
        known
    }

    /// The files of the pictures of this clip that were being made.
    fn forget(&mut self, path: &Path) -> Vec<PathBuf> {
        self.wishes.retain(|w| w.path != path);
        self.given.extract_if(.., |g| g.wish.path == path).filter_map(|g| g.file).collect()
    }
}

#[derive(Default)]
struct Desk {
    list: Mutex<List>,
    bell: Condvar,
}

impl Desk {
    fn lock(&self) -> MutexGuard<'_, List> {
        self.list.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[derive(Default)]
pub struct Thumbs {
    dir: PathBuf,
    image: u64,
    cards: HashMap<PathBuf, Card>,
    line: Option<Line>,
    wishes: Vec<Wish>,
    worker: Option<Arc<Desk>>,
}

/// The ground of a picture that is not there: that of the fields of the theme, on its dark and on its light one.
const GROUND: Color = Color::hexa(0x767680, 0.2);
const QUIET: Color = Color::hexa(0x8e8e93, 0.8);
const SURFACE: u64 = 1 << 61 | 0x7468;

impl Thumbs {
    /// `data`: the app's own folder.
    pub fn new(data: &Path) -> Thumbs {
        Thumbs { dir: data.join("thumbs"), ..Default::default() }
    }

    fn fresh(&mut self, c: &mut Canvas) {
        if video::new_surface(c, SURFACE) {
            self.cards.retain(|_, k| !matches!(k.have, Have::Card(_)));
            self.line = None;
        }
    }

    /// The picture of a clip, cut to fill `r`, with round corners; a quiet ground until it is made.
    pub fn paint(&mut self, c: &mut Canvas, r: Rect, path: &Path, radius: f32) {
        self.fresh(c);
        if r.is_empty() {
            return;
        }
        if !self.cards.contains_key(path) {
            self.cards.insert(path.into(), Card { have: Have::Asked, seen: 0, file: None });
        }
        let Some(card) = self.cards.get_mut(path) else { return };
        card.seen = self.image;
        if let Have::New(p) = &card.have {
            card.have = pix::upload(&c.target(), p).map_or(Have::Asked, Have::Card);
        }
        // (it comes softly, once: one that was there already is there at once)
        let k = c.ease(&("thumb", path), 0, matches!(card.have, Have::Card(_)) as u8 as f32, 0.25);
        if k < 1.0 {
            c.fill_round(r, radius, GROUND);
        }
        match &card.have {
            Have::Card(b) => draw::cover(&c.target(), b, r, radius, k),
            Have::Never => {
                let side = (r.h * 0.2).clamp(12.0, 30.0).min(r.w * 0.5);
                c.icon(&ic::CLIPS, r.centered(side, side), QUIET);
            }
            _ => self.wishes.push(Wish { path: path.into(), line: None }),
        }
    }

    /// Pictures of the clip at regular times, side by side over the whole of `r`.
    pub fn strip(&mut self, c: &mut Canvas, r: Rect, path: &Path, secs: f64, radius: f32) {
        self.fresh(c);
        if r.is_empty() {
            return;
        }
        if self.line.as_ref().is_none_or(|l| l.path != path) {
            self.line = Some(Line {
                path: path.into(),
                all: None,
                new: vec![],
                whole: None,
                wide: 0,
                got: [false; LINE],
                done: false,
                never: false,
                seen: 0,
                file: None,
            });
        }
        let Some(l) = &mut self.line else { return };
        l.seen = self.image;
        let rt = c.target();
        l.settle(&rt);
        let tiles = tiles(r.w / r.h, if l.wide > 0 { l.wide as f32 / TALL as f32 } else { 16.0 / 9.0 });
        let whole = |k: &[f32]| k.iter().all(|k| *k >= 1.0);
        let shown: Vec<f32> = tiles.iter().map(|i| c.ease(&("strip", path, i), 0, l.got[*i] as u8 as f32, 0.25)).collect();
        if !whole(&shown) {
            c.fill_round(r, radius, GROUND);
        }
        if let Some(b) = &l.all {
            let (w, n) = (r.w / tiles.len() as f32, tiles.len());
            for (j, (i, k)) in tiles.iter().zip(&shown).enumerate().filter(|(_, (_, k))| **k > 0.0) {
                // (its own place on real pixels, so that no line shows between two of them)
                let x0 = if j == 0 { r.x } else { c.snap(r.x + j as f32 * w) };
                let x1 = if j + 1 == n { r.right() } else { c.snap(r.x + (j + 1) as f32 * w) };
                lay(&rt, b, r, rect(x0, r.y, x1 - x0, r.h), (l.wide, *i), radius, *k);
            }
        }
        if !l.done && !l.never && secs > 0.0 {
            self.wishes.push(Wish { path: path.into(), line: Some(tiles) });
        }
    }

    /// The worker's answer.
    pub fn heard(&mut self, m: Made) {
        let Some(desk) = &self.worker else { return };
        let line = !matches!(m.what, What::Card(_) | What::Never(false));
        let over = !matches!(m.what, What::Line(_) | What::One(..));
        // (asked before the window was put away, or before the clip was written again)
        if !desk.lock().heard(m.n, over) {
            return;
        }
        if line {
            let Some(l) = self.line.as_mut().filter(|l| l.path == m.path) else { return };
            l.file = m.file.or(l.file.take());
            match m.what {
                What::Line(w) => l.wide = w,
                What::One(i, p) => l.new.push((i, p)),
                What::All(p) => (l.wide, l.whole, l.done) = (p.w / ROW as u32, Some(p), true),
                What::End => l.done = true,
                _ => l.never = true,
            }
        } else if let Some(c) = self.cards.get_mut(&m.path) {
            c.file = m.file;
            c.have = if let What::Card(p) = m.what { Have::New(p) } else { Have::Never };
        }
    }

    /// After the page is drawn: what was not shown leaves the memory.
    pub fn drawn(&mut self, c: &mut Canvas) {
        self.fresh(c);
        let now = self.image;
        self.image += 1;
        self.line.take_if(|l| l.seen != now);
        let away: Vec<(u64, PathBuf)> = self.cards.iter().filter(|(_, k)| k.seen != now).map(|(p, k)| (k.seen, p.clone())).collect();
        for p in leave(away, SPARE, |p| self.cards.get(p).is_some_and(|k| matches!(k.have, Have::Card(_)))) {
            self.cards.remove(&p);
        }
        let mut wishes = std::mem::take(&mut self.wishes);
        // (the line of the clip being watched comes after the cards: one picture each, and they are what is looked at)
        wishes.sort_by_key(|w| w.line.is_some());
        if self.worker.is_none() && !wishes.is_empty() {
            let desk = Arc::new(Desk::default());
            let (d, dir) = (desk.clone(), self.dir.clone());
            if std::thread::Builder::new().name("clip thumbs".into()).spawn(move || Worker::run(&d, dir)).is_ok() {
                self.worker = Some(desk);
            }
        }
        if let Some(d) = &self.worker {
            let mut l = d.lock();
            l.want(wishes);
            if !l.wishes.is_empty() {
                d.bell.notify_one();
            }
        }
    }

    /// The window is put away: nothing stays in memory, the worker ends.
    pub fn rest(&mut self) {
        if let Some(d) = self.worker.take() {
            d.lock().quit = true;
            d.bell.notify_one();
        }
        self.cards = HashMap::new();
        self.wishes = vec![];
        self.line = None;
    }

    /// The clip is gone, or was written again: its pictures too.
    pub fn forget(&mut self, path: &Path) {
        let making = self.worker.as_ref().map(|d| d.lock().forget(path)).unwrap_or_default();
        let card = self.cards.remove(path).and_then(|c| c.file);
        let line = self.line.take_if(|l| l.path == path).and_then(|l| l.file);
        // (not all of them are known here: its line is only when it was watched)
        let more = Id::of(path).filter(|id| !id.away).map(|id| [id.file(&self.dir, false), id.file(&self.dir, true)]);
        for f in card.iter().chain(&line).chain(&making).chain(more.iter().flatten()).flat_map(|f| pair(f)) {
            let _ = std::fs::remove_file(f);
        }
    }

    /// The bytes of the pictures in memory, for the tests.
    #[cfg(feature = "test-hook")]
    pub fn bytes(&self) -> u64 {
        let of = |b: &ID2D1Bitmap| unsafe { b.GetPixelSize() }.width as u64 * unsafe { b.GetPixelSize() }.height as u64 * 4;
        let cards = self.cards.values().map(|c| match &c.have {
            Have::Card(b) => of(b),
            Have::New(p) => p.px.len() as u64,
            _ => 0,
        });
        cards.sum::<u64>() + self.line.as_ref().and_then(|l| l.all.as_ref()).map_or(0, of)
    }
}

impl Line {
    /// Gives the graphics card what came since the last image.
    fn settle(&mut self, rt: &ID2D1RenderTarget) {
        if let Some(p) = self.whole.take() {
            self.all = pix::upload(rt, &p);
            self.got = [self.all.is_some(); LINE];
            return;
        }
        if self.new.is_empty() {
            return;
        }
        let w = self.wide.max(1);
        let all = self.all.take().or_else(|| pix::upload(rt, &Pix::new(w * ROW as u32, TALL * (LINE / ROW) as u32)));
        for (i, p) in self.new.drain(..) {
            let (x, y) = (i as u32 % ROW as u32 * w, i as u32 / ROW as u32 * TALL);
            let to = D2D_RECT_U { left: x, top: y, right: x + p.w, bottom: y + p.h };
            if (p.w, p.h) == (w, TALL)
                && let Some(b) = &all
                && unsafe { b.CopyFromMemory(Some(&to), p.px.as_ptr() as _, p.w * 4) }.is_ok()
            {
                self.got[i] = true;
            }
        }
        self.all = all;
    }
}

/// Which pictures of a line are drawn in a room `wide` times as wide as it is high, each picture being `one` times as
/// wide: as many as fit at their own shape.
fn tiles(wide: f32, one: f32) -> Vec<usize> {
    let n = ((wide / one).round() as usize).clamp(1, 200);
    (0..n).map(|j| (2 * j + 1) * LINE / (2 * n)).collect()
}

/// Draws a picture of the line (`wide`, which) in `q`, cut to fill it, seen through `r` and its round corners.
fn lay(rt: &ID2D1RenderTarget, all: &ID2D1Bitmap, r: Rect, q: Rect, (wide, i): (u32, usize), radius: f32, opacity: f32) {
    let (w, h) = (wide as f32, TALL as f32);
    // (a point of it is left out on each side: its neighbours in the file must not show)
    let k = (q.w / (w - 2.0)).max(q.h / (h - 2.0));
    let (x, y) = ((i % ROW) as f32 * w + w / 2.0, (i / ROW) as f32 * h + h / 2.0);
    let s = unsafe { all.GetSize() };
    let at = rect(q.x + q.w / 2.0 - x * k, q.y + q.h / 2.0 - y * k, s.width * k, s.height * k);
    unsafe {
        rt.PushAxisAlignedClip(&draw::rf(q), D2D1_ANTIALIAS_MODE_ALIASED);
        draw::place(rt, all, r, at, radius, opacity);
        rt.PopAxisAlignedClip();
    }
}

/// Of the cards that are not on the screen (the image they were last in, and their clip), those that leave: all but the
/// last `spare` that have a picture (`good`).
fn leave(mut away: Vec<(u64, PathBuf)>, spare: usize, good: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    away.sort_by_key(|a| std::cmp::Reverse(a.0));
    let mut kept = 0;
    away.retain(|(_, p)| {
        let stay = kept < spare && good(p);
        kept += stay as usize;
        !stay
    });
    away.into_iter().map(|a| a.1).collect()
}

// ───────────────────────── their names on the disk ─────────────────────────

/// What tells a clip from another, whatever its name and its folder.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Id {
    size: u64,
    /// When it was last written, and the date written in it.
    changed: u64,
    when: u32,
    /// The file is only in the cloud: reading it would download it.
    away: bool,
}

impl Id {
    fn of(path: &Path) -> Option<Id> {
        use std::os::windows::fs::MetadataExt;
        if let Some(id) = Id::far(path) {
            return Some(id);
        }
        let m = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
        let away = in_the_cloud(m.file_attributes());
        let when = if away { 0 } else { mp4read::facts(path).map_or(0, |f| f.when) };
        Some(Id { size: m.len(), changed: m.last_write_time(), when, away })
    }

    /// Of a file that is only in the cloud. It is asked to the folder: opening the file could be enough to download it,
    /// and it would not always say that it is not there.
    fn far(path: &Path) -> Option<Id> {
        use windows::Win32::Storage::FileSystem::{FindClose, FindFirstFileW, WIN32_FIND_DATAW};
        let mut d = WIN32_FIND_DATAW::default();
        unsafe {
            let h = FindFirstFileW(&windows::core::HSTRING::from(path), &mut d).ok()?;
            let _ = FindClose(h);
        }
        let two = |high: u32, low: u32| (high as u64) << 32 | low as u64;
        let changed = two(d.ftLastWriteTime.dwHighDateTime, d.ftLastWriteTime.dwLowDateTime);
        in_the_cloud(d.dwFileAttributes).then(|| Id { size: two(d.nFileSizeHigh, d.nFileSizeLow), changed, when: 0, away: true })
    }

    fn start(&self) -> String {
        format!("{:x}-{:x}-", self.size, self.changed)
    }

    fn name(&self, line: bool) -> String {
        format!("{}{:x}{}.jpg", self.start(), self.when, if line { ".line" } else { "" })
    }

    /// Its file, even when the date inside cannot be read.
    fn file(&self, dir: &Path, line: bool) -> PathBuf {
        let exact = dir.join(self.name(line));
        if !self.away {
            return exact;
        }
        let start = self.start();
        let is = |n: &str| n.starts_with(&start) && n.ends_with(".jpg") && n.ends_with(".line.jpg") == line;
        let all = std::fs::read_dir(dir).into_iter().flatten().flatten();
        all.map(|e| e.path()).find(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(is)).unwrap_or(exact)
    }
}

/// The two files of a clip, from one of them.
fn pair(file: &Path) -> [PathBuf; 2] {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let start = name.trim_end_matches(".jpg").trim_end_matches(".line");
    [".jpg", ".line.jpg"].map(|end| file.with_file_name(format!("{start}{end}")))
}

/// OFFLINE, RECALL_ON_OPEN, RECALL_ON_DATA_ACCESS.
fn in_the_cloud(attributes: u32) -> bool {
    attributes & (0x1000 | 0x4_0000 | 0x40_0000) != 0
}

/// A file of the folder: its name, its size, how long since it was last useful.
type Old = (String, u64, Duration);

/// Which files go: those nobody looked at for long, the lines but the last ones, what an interrupted writing left; and
/// the oldest ones when there are too many.
fn tidy(mut all: Vec<Old>, lines: usize, most: u64) -> Vec<String> {
    all.sort_by_key(|f| f.2);
    let (mut out, mut n, mut sum) = (vec![], 0, 0);
    for (name, size, age) in all {
        let line = name.ends_with(".line.jpg");
        n += line as usize;
        sum += size;
        let rest = !name.ends_with(".jpg") && age > Duration::from_secs(3600);
        if rest || age > OLD || line && n > lines || sum > most {
            sum -= size;
            out.push(name);
        }
    }
    out
}

/// The pictures of the clips that are no longer there go: they must not outlive a clip that was deleted, here or
/// elsewhere. `clips`: the size of each clip there is, and when it was changed.
pub fn only(dir: &Path, clips: &HashSet<(u64, u64)>) {
    crate::sys::gently();
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = f.file_name();
        if name.to_str().and_then(clip_of).is_some_and(|c| !clips.contains(&c)) {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

/// The clip a picture is of, by the name [`Id::name`] gave it: its size, and when it was changed.
fn clip_of(name: &str) -> Option<(u64, u64)> {
    let mut parts = name.strip_suffix(".jpg")?.split('-').map(|p| u64::from_str_radix(p, 16).ok());
    Some((parts.next()??, parts.next()??))
}

fn tidy_up(dir: &Path) {
    let now = SystemTime::now();
    let all = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| {
        let m = e.metadata().ok().filter(|m| m.is_file())?;
        Some((e.file_name().into_string().ok()?, m.len(), now.duration_since(m.modified().ok()?).unwrap_or_default()))
    });
    for name in tidy(all.collect(), LINES, MOST) {
        let _ = std::fs::remove_file(dir.join(name));
    }
}

/// A picture of the folder. It is marked as useful, once a day at most.
fn kept(file: &Path) -> Option<Pix> {
    let bytes = std::fs::read(file).ok()?;
    let p = pix::decode(&bytes)?;
    let old = std::fs::metadata(file).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
    if old.is_some_and(|d| d.as_secs() > 86_400)
        && let Ok(f) = std::fs::OpenOptions::new().write(true).open(file)
    {
        let _ = f.set_modified(SystemTime::now());
    }
    Some(p)
}

// ───────────────────────── the worker ─────────────────────────

/// Where a clip's picture is taken: 4 seconds before the end, for that is what made the person press the key; then
/// where else to look when that one is black (a death, a loading screen).
fn moments(secs: i64) -> Vec<i64> {
    let first = if secs >= 8 * SECOND { secs - 4 * SECOND } else { secs / 2 };
    let mut out = vec![first];
    for t in [first - 2 * SECOND, first - 5 * SECOND, secs / 2, secs / 4] {
        if t > 0 && !out.iter().any(|o| (o - t).abs() < SECOND / 2) {
            out.push(t);
        }
    }
    out
}

/// How bright a picture is (0 to 255), by some of its points.
fn light(p: &Pix) -> f32 {
    let some = p.px.as_chunks::<4>().0.iter().step_by(23);
    let (n, sum) = some.fold((0u32, 0u64), |(n, s), q| (n + 1, s + (q[0] as u64 + 6 * q[1] as u64 + 3 * q[2] as u64) / 10));
    sum as f32 / n.max(1) as f32
}

/// The size of a card's picture of a clip of (w, h): it fills [`CARD`], and is never much larger.
fn card_size(w: u32, h: u32) -> (u32, u32) {
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    let k = (CARD.0 as f32 / w).max(CARD.1 as f32 / h).min(720.0 / w).min(480.0 / h).min(1.0);
    (((w * k).round() as u32).max(2), ((h * k).round() as u32).max(2))
}

struct Worker<'a> {
    desk: &'a Desk,
    dir: PathBuf,
    /// The graphics card, while there is work (None inside: it cannot do it).
    gpu: Option<Option<Rc<Gpu>>>,
    /// The files that cannot be read, by name: not tried again.
    bad: HashSet<String>,
    /// Something was written: the folder is worth a look once there is nothing else to do.
    wrote: bool,
}

impl Worker<'_> {
    fn run(desk: &Desk, dir: PathBuf) {
        pix::init_thread();
        crate::sys::gently();
        let _session = mf::Session::start();
        let mut me = Worker { desk, dir, gpu: None, bad: HashSet::new(), wrote: false };
        while let Some((n, w)) = me.next() {
            match &w.line {
                None => {
                    let (p, file) = me.card(n, &w.path);
                    me.tell(n, &w.path, p.map_or(What::Never(false), What::Card), file);
                }
                Some(first) => {
                    let end = me.line(n, &w.path, first).unwrap_or((What::Never(true), None));
                    me.tell(n, &w.path, end.0, end.1);
                }
            }
        }
    }

    fn tell(&self, n: u64, path: &Path, what: What, file: Option<PathBuf>) {
        msg::post(msg::Msg::Thumb(Made { path: path.into(), n, what, file }));
    }

    /// The next thing to make. None: it is over.
    fn next(&mut self) -> Option<(u64, Wish)> {
        let mut l = self.desk.lock();
        loop {
            if l.quit {
                return None;
            }
            if let Some(w) = l.take() {
                return Some(w);
            }
            if self.gpu.is_none() && !self.wrote {
                l = self.desk.bell.wait(l).unwrap_or_else(|e| e.into_inner());
                continue;
            }
            // nothing to do for a few seconds: the graphics card and its memory are let go
            let (back, late) = self.desk.bell.wait_timeout(l, Duration::from_secs(3)).unwrap_or_else(|e| e.into_inner());
            l = back;
            if late.timed_out() && l.wishes.is_empty() && !l.quit {
                drop(l);
                self.gpu = None;
                if std::mem::take(&mut self.wrote) {
                    tidy_up(&self.dir);
                }
                l = self.desk.lock();
            }
        }
    }

    /// The clip's pictures: by the graphics card if it can.
    fn film(&mut self, path: &Path) -> Option<Film> {
        let gpu = self.gpu.get_or_insert_with(|| Gpu::new().ok().map(Rc::new)).clone();
        let hold = Hold::new(path);
        let with = |g: Option<&Rc<Gpu>>| Film::begun(&hold, g).ok().map(|f| f.0);
        gpu.as_ref().and_then(|g| with(Some(g))).or_else(|| with(None))
    }

    /// The file of the picture being made, so that [`Thumbs::forget`] finds it.
    fn names(&self, n: u64, file: &Path) {
        if let Some(g) = self.desk.lock().given.iter_mut().find(|g| g.n == n) {
            g.file = Some(file.into());
        }
    }

    fn save(&mut self, n: u64, file: &Path, p: &Pix) {
        if let Some(b) = pix::encode(p, Some(82)) {
            self.wrote |= files::write_whole(file, &b).is_ok();
            // (the clip was binned meanwhile: nothing of it stays)
            if !self.desk.lock().wanted(n) {
                let _ = std::fs::remove_file(file);
            }
        }
    }

    fn card(&mut self, n: u64, path: &Path) -> (Option<Pix>, Option<PathBuf>) {
        #[cfg(feature = "test-hook")]
        if let Some(p) = made_up(path, 0.0, CARD.0, CARD.1) {
            return (Some(p), None);
        }
        let Some(id) = Id::of(path) else { return (None, None) };
        let file = id.file(&self.dir, false);
        self.names(n, &file);
        if let Some(p) = kept(&file) {
            return (Some(p), Some(file));
        }
        if id.away || self.bad.contains(&id.name(false)) {
            return (None, None);
        }
        let p = self.film(path).and_then(|mut f| {
            let (w, h) = card_size(f.w, f.h);
            let mut best: Option<(f32, Pix)> = None;
            for t in moments(f.secs) {
                if let Some(p) = picture(&mut f, t, 0, 90, w, h) {
                    let l = light(&p);
                    if best.as_ref().is_none_or(|b| l > b.0) {
                        best = Some((l, p));
                    }
                }
                if best.as_ref().is_some_and(|b| b.0 >= 12.0) {
                    break;
                }
            }
            best.map(|b| b.1)
        });
        match &p {
            // (deleted while its picture was made: nothing of it stays)
            Some(p) if path.exists() => self.save(n, &file, p),
            Some(_) => {}
            // (one that another program holds for a moment is not a damaged one)
            None if std::fs::File::open(path).is_ok() => {
                self.bad.insert(id.name(false));
            }
            None => {}
        }
        (p, Some(file))
    }

    /// The line of a clip, told picture after picture; its last word.
    fn line(&mut self, n: u64, path: &Path, first: &[usize]) -> Option<(What, Option<PathBuf>)> {
        let order = first.iter().copied().chain(0..LINE);
        #[cfg(feature = "test-hook")]
        if is_made_up(path) {
            self.tell(n, path, What::Line(192), None);
            let mut done = [false; LINE];
            for i in order.filter(|i| !std::mem::replace(&mut done[*i], true)) {
                self.tell(n, path, What::One(i, made_up(path, i as f32 / LINE as f32, 192, TALL)?), None);
            }
            return Some((What::End, None));
        }
        let id = Id::of(path)?;
        let file = id.file(&self.dir, true);
        self.names(n, &file);
        if let Some(p) = kept(&file).filter(|p| p.w.is_multiple_of(ROW as u32) && p.h == TALL * (LINE / ROW) as u32) {
            return Some((What::All(p), Some(file)));
        }
        if id.away || self.bad.contains(&id.name(false)) {
            return None;
        }
        let mut f = self.film(path)?;
        let wide = ((TALL as f32 * f.w as f32 / f.h.max(1) as f32).round() as u32).clamp(TALL / 2, TALL * 3);
        self.tell(n, path, What::Line(wide), None);
        let mut all = Pix::new(wide * ROW as u32, TALL * (LINE / ROW) as u32);
        let mut done = [false; LINE];
        for i in order {
            if std::mem::replace(&mut done[i], true) {
                continue;
            }
            {
                // (the window closed, or shows another clip: what is on the screen comes first)
                let l = self.desk.lock();
                if l.quit || !l.wanted(n) {
                    return Some((What::End, None));
                }
            }
            let t = (f.secs as i128 * (2 * i as i128 + 1) / (2 * LINE as i128)) as i64;
            // (a whole picture near enough costs one picture to decode, not sixty)
            let near = (f.secs / LINE as i64 / 2).min(SECOND);
            let p = picture(&mut f, t, near, 60, wide, TALL).unwrap_or_else(|| Pix::new(wide, TALL));
            let row = wide as usize * 4;
            let to = (i / ROW * TALL as usize * ROW + i % ROW) * row;
            for (y, l) in p.px.chunks_exact(row).enumerate() {
                let at = to + y * row * ROW;
                all.px[at..at + row].copy_from_slice(l);
            }
            self.tell(n, path, What::One(i, p), None);
        }
        if path.exists() {
            self.save(n, &file, &all);
        }
        Some((What::End, Some(file)))
    }
}

/// The picture at `t`, or one that comes at most `near` before it (or the one reached after reading `most` of them), made
/// small.
fn picture(f: &mut Film, t: i64, near: i64, most: usize, w: u32, h: u32) -> Option<Pix> {
    f.go(t).ok()?;
    let mut shot = f.next().ok()??;
    for _ in 0..most {
        if shot.at + f.step / 2 >= t - near {
            break;
        }
        match f.next() {
            Ok(Some(s)) => shot = s,
            _ => break,
        }
    }
    // (twice as large first: in one go, the card leaves out too many points)
    let mut p = Pix::default();
    f.read(&shot, (w * 2).min(f.w).max(w), (h * 2).min(f.h).max(h), &mut p).ok()?;
    if (p.w, p.h) == (w, h) { Some(p) } else { pix::scaled(&p, w, h) }
}

/// Tests: a clip of the made-up library, whose file does not exist.
#[cfg(feature = "test-hook")]
pub fn is_made_up(path: &Path) -> bool {
    std::env::var_os("PLUME_REPLAY_SAMPLE").is_some() && !path.exists()
}

/// Tests: a picture for such a clip. `t`: 0 to 1, along it.
#[cfg(feature = "test-hook")]
pub fn made_up(path: &Path, t: f32, w: u32, h: u32) -> Option<Pix> {
    is_made_up(path).then(|| scenes::draw(path, t, w, h))
}

#[cfg(feature = "test-hook")]
#[path = "scenes.rs"]
mod scenes;

#[cfg(test)]
mod tests {
    use super::*;

    const S: i64 = SECOND;

    #[test]
    fn the_picture_is_what_made_one_press_the_key() {
        assert_eq!(moments(60 * S)[0], 56 * S);
        assert_eq!(moments(8 * S)[0], 4 * S);
        assert_eq!(moments(7 * S)[0], 7 * S / 2, "a short clip: its middle");
        assert_eq!(moments(0), [0]);
        // when it is black: a little earlier at first, never out of the clip, never twice the same place
        assert_eq!(moments(60 * S)[1..3], [54 * S, 51 * S]);
        for secs in [S / 2, 3 * S, 9 * S, 600 * S] {
            let m = moments(secs);
            assert!(m.iter().all(|t| (0..secs).contains(t)) && m.len() <= 5);
            assert!(m.iter().enumerate().all(|(i, a)| m[..i].iter().all(|b| (a - b).abs() >= S / 2)));
        }
        let of = |v: u8| Pix { w: 64, h: 36, px: [v, v, v, 255].repeat(64 * 36) };
        assert!(light(&of(3)) < 12.0 && light(&of(40)) > 12.0);
    }

    fn card(p: &str) -> Wish {
        Wish { path: p.into(), line: None }
    }

    #[test]
    fn only_what_is_on_the_screen_is_made() {
        let mut l = List::default();
        l.want(vec![card("a"), card("b"), card("c")]);
        let a = l.take().unwrap();
        assert_eq!(a.1, card("a"));
        // it scrolled on: b and c are forgotten, a is being made and is not asked for twice
        l.want(vec![card("a"), card("x"), card("y")]);
        assert_eq!(l.wishes, [card("x"), card("y")]);
        assert!(l.heard(a.0, true));
        assert!(!l.heard(a.0, true), "once");
        // 2,000 clips go by, the worker takes one now and then
        let mut made = 0;
        for i in 0..2000 {
            l.want((i..i + 20).map(|n| card(&n.to_string())).collect());
            if i % 100 == 0 {
                made += l.take().is_some() as usize;
            }
        }
        assert!(made == 20 && l.wishes.len() <= 20);
        // a clip that is gone: what comes for it is not wanted
        let (n, w) = l.take().unwrap();
        l.given.iter_mut().find(|g| g.n == n).unwrap().file = Some("its.jpg".into());
        assert_eq!(l.forget(&w.path), [PathBuf::from("its.jpg")]);
        // even when it was written again and is being made anew
        l.want(vec![w.clone()]);
        let again = l.take().unwrap();
        assert!(again.1 == w && !l.heard(n, true) && l.heard(again.0, true));
    }

    #[test]
    fn a_line_left_is_not_finished() {
        let line = |p: &str| Wish { path: p.into(), line: Some(vec![3, 9]) };
        let mut l = List::default();
        l.want(vec![card("a"), line("a")]);
        let (one, all) = (l.take().unwrap(), l.take().unwrap());
        assert!(one.1 == card("a") && all.1 == line("a") && l.take().is_none());
        assert!(l.heard(all.0, false) && l.heard(all.0, false), "picture after picture");
        l.want(vec![]);
        assert!(!l.wanted(all.0), "its worker sees that nobody wants it");
        assert!(l.heard(one.0, true), "a card is finished: it is one picture");
        // left and come back to at once: the last word of the first work does not end the second one
        l.want(vec![line("a")]);
        let new = l.take().unwrap();
        assert!(!l.heard(all.0, true) && l.wanted(new.0));
    }

    #[test]
    fn a_line_fills_its_room_with_pictures_of_their_shape() {
        assert_eq!(tiles(16.0 / 9.0, 16.0 / 9.0), [16]);
        assert_eq!(tiles(2.0 * 16.0 / 9.0, 16.0 / 9.0), [8, 24]);
        for (wide, one, n) in [(18.0, 1.78, 10), (18.0, 0.56, 32), (0.1, 1.78, 1), (100.0, 0.5, 200)] {
            let t = tiles(wide, one);
            assert_eq!(t.len(), n);
            assert!(t.is_sorted() && t.iter().all(|i| *i < LINE));
        }
    }

    #[test]
    fn what_left_the_screen_leaves_the_memory() {
        let away = || (0..50).map(|i| (i, PathBuf::from(i.to_string()))).collect::<Vec<_>>();
        let out = leave(away(), 24, |_| true);
        assert_eq!(out.len(), 26);
        assert!(out.contains(&"0".into()) && !out.contains(&"49".into()), "the last seen stay");
        assert_eq!(leave(away(), 24, |_| false).len(), 50, "those without a picture are nothing to keep");
    }

    #[test]
    fn a_card_is_small_and_keeps_the_shape() {
        assert_eq!(card_size(1920, 1080), (480, 270));
        assert_eq!(card_size(3840, 1080), (720, 203));
        assert_eq!(card_size(320, 180), (320, 180), "never made larger");
        let (w, h) = card_size(1080, 1920);
        assert!(w <= 480 && h == 480);
        assert_eq!(card_size(0, 0), (2, 2));
    }

    #[test]
    fn the_pictures_of_a_clip_that_is_gone_go_too() {
        let d = std::env::temp_dir().join(format!("plume-replay-test-thumbs-gone-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (here, gone) = (Id { size: 700, changed: 1 << 60, when: 9, away: false }, Id { size: 700, changed: 5, when: 9, away: false });
        assert_eq!((clip_of(&here.name(true)), clip_of(&gone.name(false))), (Some((700, 1 << 60)), Some((700, 5))));
        let other = "being written.tmp";
        for n in [here.name(false), here.name(true), gone.name(false), gone.name(true), other.into()] {
            std::fs::write(d.join(n), b"").unwrap();
        }
        let clips = HashSet::from([(700, 1 << 60)]);
        std::thread::scope(|s| s.spawn(|| only(&d, &clips)).join().unwrap());
        let mut left: Vec<String> = std::fs::read_dir(&d).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, [here.name(false), here.name(true), other.into()]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_renamed_clip_keeps_its_pictures() {
        let d = std::env::temp_dir().join(format!("plume-replay-test-thumbs-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (a, b, c) = (d.join("a.mp4"), d.join("other name.mp4"), d.join("c.mp4"));
        std::fs::write(&a, b"one").unwrap();
        let old = SystemTime::now() - Duration::from_secs(90);
        std::fs::File::options().write(true).open(&a).unwrap().set_modified(old).unwrap();
        let id = Id::of(&a).unwrap();
        assert!(id.name(false) != id.name(true) && id.name(true).ends_with(".line.jpg"));
        let two = [d.join(id.name(false)), d.join(id.name(true))];
        assert!(pair(&two[0]) == two && pair(&two[1]) == two);
        std::fs::rename(&a, &b).unwrap();
        assert_eq!(Id::of(&b).unwrap().name(false), id.name(false));
        // another clip, or the same one written again, has its own
        std::fs::write(&c, b"two").unwrap();
        assert_ne!(Id::of(&c).unwrap().name(false), id.name(false));
        std::fs::write(&b, b"one").unwrap();
        assert_ne!(Id::of(&b).unwrap().name(false), id.name(false));
        assert!(Id::of(&d).is_none() && Id::of(&d.join("none.mp4")).is_none());
        // only in the cloud: the date inside is not read, its picture is found all the same
        std::fs::write(d.join("3-5-77.line.jpg"), b"").unwrap();
        std::fs::write(d.join("3-5-77.jpg"), b"").unwrap();
        let far = Id { size: 3, changed: 5, when: 0, away: true };
        assert_eq!((far.file(&d, false), far.file(&d, true)), (d.join("3-5-77.jpg"), d.join("3-5-77.line.jpg")));
        use windows::Win32::Storage::FileSystem::*;
        unsafe { SetFileAttributesW(&windows::core::HSTRING::from(c.as_path()), FILE_ATTRIBUTE_OFFLINE) }.unwrap();
        assert!(Id::of(&c).is_some_and(|i| i.away && i.size == 3) && Id::far(&b).is_none());
        assert!(in_the_cloud(0x1020) && in_the_cloud(0x40_0020) && in_the_cloud(0x4_0000) && !in_the_cloud(0x20));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_folder_stays_small() {
        let day = Duration::from_secs(86_400);
        let f = |n: &str, size: u64, age: Duration| (n.to_string(), size, age);
        // nothing to do
        assert!(tidy(vec![f("a.jpg", 30_000, day), f("b.line.jpg", 99_000, 9 * day)], 30, MOST).is_empty());
        // nobody looked at it for long; a writing that was interrupted; one that is going on
        let all = vec![f("a.jpg", 1, 61 * day), f("b.tmp", 1, day), f("c.tmp", 1, Duration::from_secs(5)), f("d.jpg", 1, day)];
        let mut out = tidy(all, 30, MOST);
        out.sort();
        assert_eq!(out, ["a.jpg", "b.tmp"]);
        // the last thirty lines
        let all = (0..34).map(|i| f(&format!("{i}.line.jpg"), 1, day * i)).collect();
        assert_eq!(tidy(all, 30, MOST), ["30.line.jpg", "31.line.jpg", "32.line.jpg", "33.line.jpg"]);
        // too many: the oldest ones
        let all = (0..10).rev().map(|i| f(&format!("{i}.jpg"), 40, day * i)).collect();
        assert_eq!(tidy(all, 30, 300), ["7.jpg", "8.jpg", "9.jpg"]);
    }
}
