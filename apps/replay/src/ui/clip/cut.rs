//! The clip's page without its drawing: what is kept of a clip and where it can be cut, places on its line, the frame
//! for phones, the keys, and the words of times and dates.

use crate::{files::When, i18n, mp4read::Facts};
use plume_ui::{Mods, Rect, dates, lang, rect};

/// The shortest part that can be kept, in seconds.
pub const LEAST: f64 = 1.0;

/// What is kept of a clip: between two ends.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cut {
    pub secs: f64,
    pub fps: f64,
    /// The times of the whole pictures: the start can only be one of them, or everything would be encoded again.
    whole: Vec<f64>,
    pub from: f64,
    pub until: f64,
}

impl Cut {
    /// All of a clip of `secs` seconds. Until its file is read: a whole picture every `every` seconds.
    pub fn new(secs: f64, every: f64) -> Cut {
        let n = if every > 0.0 { (secs / every).ceil().min(100_000.0) as usize } else { 0 };
        Cut { secs, fps: 60.0, whole: (0..n.max(1)).map(|i| i as f64 * every).collect(), from: 0.0, until: secs }
    }

    /// What the file says; the ends already chosen stay where they were, as near as they can.
    pub fn learn(&mut self, f: &Facts) {
        let kept = self.kept();
        if f.secs > 0.0 {
            self.secs = f.secs;
        }
        if f.fps > 0.0 {
            self.fps = f.fps;
        }
        if !f.whole.is_empty() {
            self.whole = f.whole.clone();
        }
        (self.from, self.until) = (0.0, self.secs);
        if let Some((a, b)) = kept {
            self.end(b);
            self.start(a);
        }
    }

    /// The part, when something is left out.
    pub fn kept(&self) -> Option<(f64, f64)> {
        (self.from > 0.0 || self.until < self.secs).then_some((self.from, self.until))
    }

    pub fn long(&self) -> f64 {
        self.until - self.from
    }

    /// Long enough for something to be left out.
    pub fn can(&self) -> bool {
        self.secs > LEAST + 0.1
    }

    /// One picture, in seconds.
    pub fn picture(&self) -> f64 {
        1.0 / self.fps.max(1.0)
    }

    /// The last picture of the part: what is seen at its end.
    pub fn last(&self) -> f64 {
        (self.until - self.picture()).max(self.from)
    }

    pub fn all(&mut self) {
        (self.from, self.until) = (0.0, self.secs);
    }

    /// The first whole picture counts as the very start: nothing is before it.
    fn settle(&mut self, from: f64) {
        self.from = if self.whole.first().is_some_and(|w| from <= *w) { 0.0 } else { from };
    }

    /// The start goes to the whole picture nearest to `t` that leaves enough before the end.
    pub fn start(&mut self, t: f64) {
        let most = self.until - LEAST;
        let n = self.whole.partition_point(|w| *w <= most + 1e-6);
        let list = &self.whole[..n];
        let i = list.partition_point(|w| *w < t);
        let near = [i.checked_sub(1), Some(i)].into_iter().flatten().filter_map(|i| list.get(i)).min_by(|a, b| (*a - t).abs().total_cmp(&(*b - t).abs()));
        if self.can()
            && let Some(w) = near.copied()
        {
            self.settle(w);
        }
    }

    /// The end goes to the picture nearest to `t`.
    pub fn end(&mut self, t: f64) {
        if !self.can() {
            return;
        }
        let p = self.picture();
        let t = ((t / p).round() * p).max(self.from + LEAST);
        self.until = if t >= self.secs - p * 0.6 { self.secs } else { t };
    }

    /// What is at `t` begins the part: the whole picture at it or before it, so that nothing wanted is lost. An end that
    /// was before goes back to the end of the clip.
    pub fn start_here(&mut self, t: f64) {
        if !self.can() {
            return;
        }
        if self.until < t + LEAST {
            self.until = self.secs;
        }
        let t = t.min(self.until - LEAST);
        let i = self.whole.partition_point(|w| *w <= t + 1e-6);
        let w = i.checked_sub(1).map_or(0.0, |i| self.whole[i]);
        self.settle(w);
    }

    /// The picture seen at `t` is the last of the part. A start that was after goes back to the start of the clip.
    pub fn end_here(&mut self, t: f64) {
        if t < self.from + LEAST {
            self.from = 0.0;
        }
        self.end(t + self.picture());
    }

    /// The start, a little further or back: by a second, or (`fine`) to the next whole picture. It always moves when
    /// it can.
    pub fn nudge_start(&mut self, more: bool, fine: bool) {
        let was = self.from;
        if !fine {
            self.start(was + if more { 1.0 } else { -1.0 });
        }
        if self.from == was {
            let i = if more { self.whole.partition_point(|w| *w <= was + 1e-6) } else { self.whole.partition_point(|w| *w < was - 1e-6).wrapping_sub(1) };
            if let Some(w) = self.whole.get(i).copied() {
                self.start(w);
            }
        }
    }

    /// The end, a little further or back: by a second, or (`fine`) by one picture.
    pub fn nudge_end(&mut self, more: bool, fine: bool) {
        let by = if fine { self.picture() } else { 1.0 };
        self.end(self.until + if more { by } else { -by });
    }
}

/// Where the time `t` is on a line `l` that shows `secs` seconds.
pub fn x_of(l: Rect, secs: f64, t: f64) -> f32 {
    if secs <= 0.0 { l.x } else { l.x + l.w * (t / secs).clamp(0.0, 1.0) as f32 }
}

/// The time at `x` on that line.
pub fn t_of(l: Rect, secs: f64, x: f32) -> f64 {
    if l.w <= 0.0 { 0.0 } else { ((x - l.x) / l.w).clamp(0.0, 1.0) as f64 * secs }
}

/// A picture of this size, whole in `r`, in its middle.
pub fn fit(r: Rect, size: (u32, u32)) -> Rect {
    let (w, h) = (size.0.max(1) as f32, size.1.max(1) as f32);
    let k = (r.w / w).min(r.h / h);
    rect(r.x + (r.w - w * k) / 2.0, r.y + (r.h - h * k) / 2.0, w * k, h * k)
}

/// A picture of this size is wide enough for a tall one to be cut in it.
pub fn wide(size: (u32, u32)) -> bool {
    size.0 as f32 * 16.0 > size.1 as f32 * 9.0 * 1.02
}

/// The tall frame (9:16) on the picture drawn in `v`: `at` goes from its left (0) to its right (1).
pub fn frame(v: Rect, at: f32) -> Rect {
    let w = (v.h * 9.0 / 16.0).min(v.w);
    rect(v.x + (v.w - w) * at.clamp(0.0, 1.0), v.y, w, v.h)
}

/// `at` for a frame whose left edge is asked at `x`.
pub fn frame_at(v: Rect, x: f32) -> f32 {
    let room = v.w - frame(v, 0.0).w;
    if room <= 0.0 { 0.5 } else { ((x - v.x) / room).clamp(0.0, 1.0) }
}

/// What the page can be asked, by a button or a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Play,
    /// Pictures further, or back.
    Step(i32),
    /// Seconds further, or back.
    Skip(i32),
    First,
    Last,
    /// Points of volume.
    Louder(i32),
    Mute,
    Loop,
    Full,
    /// The part starts, ends, where the player is.
    StartHere,
    EndHere,
    Copy,
    /// The picture that is seen, copied as it is in the clip.
    Picture,
    Small,
    /// The part as a new clip.
    Keep,
    /// The part in the place of the clip.
    Trim,
    /// The tall frame for phones: shown, moved (hundredths), done, left.
    Phones,
    Slide(i32),
    PhonesSave,
    Cancel,
    Stop,
    More,
    Folder,
    Outside,
    PlumeCut,
    Star,
    Name,
    Bin,
    /// The next clip of the library (1), the one before (-1).
    Other(i32),
    Back,
}

/// What a key does. `held`: it repeats because it stays pressed; `phones`: the tall frame is shown.
pub fn key(vk: u16, m: Mods, held: bool, phones: bool) -> Option<Act> {
    if m.alt {
        return None;
    }
    if m.ctrl {
        return match vk {
            _ if held => None,
            0x43 => Some(if m.shift { Act::Picture } else { Act::Copy }),
            0x53 if !m.shift && !phones => Some(Act::Trim),
            _ => None,
        };
    }
    // those that go on while the key stays pressed
    let act = match vk {
        0x25 | 0x27 if phones => Some(Act::Slide(if vk == 0x27 { 1 } else { -1 } * if m.shift { 10 } else { 2 })),
        0x25 => Some(Act::Skip(-1)),
        0x27 => Some(Act::Skip(1)),
        0x4A => Some(Act::Skip(-5)),
        0x4C => Some(Act::Skip(5)),
        0x26 => Some(Act::Louder(5)),
        0x28 => Some(Act::Louder(-5)),
        0xBC => Some(Act::Step(-1)),
        0xBE => Some(Act::Step(1)),
        _ => None,
    };
    if act.is_some() || held {
        return act;
    }
    Some(match vk {
        0x20 | 0x4B => Act::Play,
        0x24 => Act::First,
        0x23 => Act::Last,
        0x4D => Act::Mute,
        0x7A => Act::Full,
        0x1B => Act::Back,
        0x0D if phones => Act::PhonesSave,
        // (while the frame is chosen nothing else of the clip changes)
        _ if phones => return None,
        0x0D => Act::Keep,
        0x49 => Act::StartHere,
        0x4F => Act::EndHere,
        0x46 => Act::Star,
        0x71 => Act::Name,
        0x2E => Act::Bin,
        0x21 => Act::Other(-1),
        0x22 => Act::Other(1),
        _ => return None,
    })
}

/// The clip after `here` in a list, or the one before, among those that `shown` accepts. `here` itself may not be one
/// of them (it has just lost its star).
pub fn beside<T>(list: &[T], here: usize, by: i32, shown: impl Fn(&T) -> bool) -> Option<&T> {
    if by > 0 { list.iter().skip(here + 1).find(|c| shown(c)) } else { list.iter().take(here).rev().find(|c| shown(c)) }
}

/// "0:12.4", "1:02:03.4": to the tenth, never rounded up.
pub fn tenths(secs: f64) -> String {
    let n = if secs.is_finite() { (secs.max(0.0) * 10.0 + 1e-3) as u64 } else { 0 };
    let point = if i18n::decimal_comma() { ',' } else { '.' };
    format!("{}{point}{}", crate::draw::clock((n / 10) as f64), n % 10)
}

/// How long a part is: "17.4 s", "1:12.4".
pub fn length(secs: f64) -> String {
    if secs >= 60.0 - 1e-3 {
        return tenths(secs);
    }
    let n = tenths(secs);
    let n = n.strip_prefix("0:").unwrap_or(&n);
    i18n::fill(i18n::tr("{} s"), &[n.strip_prefix('0').unwrap_or(n)])
}

/// The number of a day (any two are compared).
fn day_number(w: &When) -> i64 {
    let (y, m) = if w.mo <= 2 { (w.y - 1, w.mo as i64 + 9) } else { (w.y, w.mo as i64 - 3) };
    365 * y + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (153 * m + 2) / 5 + w.d as i64
}

/// "Today 21:14", "December 21 21:14", with the year when it is another one.
pub fn moment(w: &When, now: &When) -> String {
    let l = lang::current();
    let day = match day_number(now) - day_number(w) {
        0 => dates::today(l).to_string(),
        1 => dates::yesterday(l).to_string(),
        _ if w.y == now.y => dates::day_month(l, w.d, w.mo),
        _ => dates::date(l, w.d, w.mo, w.y),
    };
    format!("{day} {}:{:02}", w.h, w.mi)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(secs: f64) -> Cut {
        Cut::new(secs, 1.0)
    }

    #[test]
    fn a_place_on_the_line_is_a_time_and_back() {
        let l = rect(100.0, 0.0, 800.0, 50.0);
        assert_eq!(x_of(l, 60.0, 30.0), 500.0);
        assert_eq!((t_of(l, 60.0, 500.0), t_of(l, 60.0, 0.0), t_of(l, 60.0, 9999.0)), (30.0, 0.0, 60.0));
        for i in 0..=60 {
            assert!((t_of(l, 60.0, x_of(l, 60.0, i as f64)) - i as f64).abs() < 1e-3);
        }
        // a clip whose length is not known yet, a window with no room
        assert_eq!((x_of(l, 0.0, 5.0), t_of(rect(0.0, 0.0, 0.0, 9.0), 60.0, 5.0)), (100.0, 0.0));
    }

    #[test]
    fn the_start_sticks_to_whole_pictures() {
        let mut c = cut(60.0);
        assert_eq!(c.kept(), None);
        c.start(12.4);
        assert_eq!(c.kept(), Some((12.0, 60.0)));
        c.start(12.6);
        assert_eq!(c.from, 13.0);
        c.start(0.3);
        assert_eq!(c.kept(), None, "back to the very start: nothing is left out");
        // never less than a second before the end
        c.end(5.5);
        c.start(40.0);
        assert_eq!(c.from, 4.0);
        // from the file: whole pictures where it has them, the first a little after zero
        c.learn(&Facts { secs: 60.0, fps: 30.0, whole: vec![0.02, 2.1, 7.9, 30.0], ..Default::default() });
        assert_eq!((c.from, c.fps), (2.1, 30.0));
        c.start(0.0);
        assert_eq!(c.from, 0.0);
    }

    #[test]
    fn the_end_goes_to_any_picture() {
        let mut c = cut(60.0);
        c.end(21.604);
        assert!((c.until * 60.0 - (c.until * 60.0).round()).abs() < 1e-6 && (c.until - 21.6).abs() < 0.01);
        assert!((c.last() - (c.until - 1.0 / 60.0)).abs() < 1e-9, "what is seen is the last picture kept");
        c.start(20.0);
        c.end(3.0);
        assert_eq!(c.until, 21.0, "at least a second");
        c.end(59.995);
        assert_eq!(c.until, 60.0);
        // too short to be cut: nothing moves
        let mut s = cut(1.0);
        s.end(0.2);
        s.start(0.9);
        s.start_here(0.5);
        s.end_here(0.5);
        assert_eq!(s.kept(), None);
    }

    #[test]
    fn i_and_o_take_what_is_seen() {
        let mut c = cut(60.0);
        c.start_here(12.9);
        assert_eq!(c.from, 12.0, "the whole picture before, so that the moment is in it");
        c.end_here(30.0);
        assert!((c.until - 30.0 - c.picture()).abs() < 1e-6);
        c.start_here(45.2);
        assert_eq!(c.kept(), Some((45.0, 60.0)), "after the end: the end goes back to the end");
        c.end_here(10.0);
        assert_eq!(c.from, 0.0, "before the start: the start goes back to the start");
        c.all();
        c.start_here(59.9);
        assert_eq!(c.from, 59.0);
    }

    #[test]
    fn the_keyboard_always_moves_an_end() {
        let mut c = Cut::new(60.0, 4.0);
        c.nudge_start(true, false);
        assert_eq!(c.from, 4.0, "a second is less than what is between two whole pictures: the next one");
        c.nudge_start(true, true);
        assert_eq!(c.from, 8.0);
        c.nudge_start(false, false);
        c.nudge_start(false, true);
        c.nudge_start(false, true);
        assert_eq!(c.from, 0.0);
        c.nudge_end(true, false);
        assert_eq!(c.until, 60.0);
        c.nudge_end(false, false);
        assert_eq!(c.until, 59.0);
        c.nudge_end(false, true);
        assert!((c.until - (59.0 - 1.0 / 60.0)).abs() < 1e-6);
        // the last place it can have
        c.end(9.0);
        c.nudge_start(true, false);
        c.nudge_start(true, false);
        c.nudge_start(true, false);
        assert_eq!(c.from, 8.0);
    }

    #[test]
    fn the_tall_frame_stays_in_the_picture() {
        let v = fit(rect(0.0, 0.0, 1600.0, 1000.0), (1920, 1080));
        assert_eq!(v, rect(0.0, 50.0, 1600.0, 900.0));
        for at in [0.0, 0.3, 1.0] {
            let f = frame(v, at);
            assert!((f.w / f.h - 9.0 / 16.0).abs() < 1e-4 && f.x >= v.x && f.right() <= v.right() + 0.01);
            assert!((frame_at(v, f.x) - at).abs() < 1e-4);
        }
        assert_eq!((frame_at(v, -500.0), frame_at(v, 5000.0)), (0.0, 1.0));
        assert!(wide((1920, 1080)) && wide((1024, 768)) && !wide((1080, 1920)) && !wide((720, 1600)));
        // (as tall as the frame already: it is all of it)
        assert_eq!(frame(fit(rect(0.0, 0.0, 90.0, 160.0), (1080, 1920)), 0.7), rect(0.0, 0.0, 90.0, 160.0));
    }

    #[test]
    fn keys() {
        let (n, s, c, a) =
            (Mods::default(), Mods { shift: true, ..Mods::default() }, Mods { ctrl: true, ..Mods::default() }, Mods { alt: true, ..Mods::default() });
        assert_eq!((key(0x20, n, false, false), key(0x4B, n, false, false)), (Some(Act::Play), Some(Act::Play)));
        assert_eq!((key(0x4A, n, false, false), key(0x27, n, true, false)), (Some(Act::Skip(-5)), Some(Act::Skip(1))));
        // held down, these would act many times: a clip after another in the bin
        for vk in [0x20, 0x2E, 0x46, 0x0D, 0x22, 0x7A] {
            assert_eq!(key(vk, n, true, false), None, "{vk:x}");
            assert!(key(vk, n, false, false).is_some());
        }
        assert_eq!((key(0x43, c, false, false), key(0x43, n, false, false), key(0x2E, c, false, false)), (Some(Act::Copy), None, None));
        let cs = Mods { ctrl: true, shift: true, ..Mods::default() };
        // (a part in the place of its clip: never by a key that stays pressed, nor while the frame for phones is chosen)
        assert_eq!(
            (key(0x53, c, false, false), key(0x53, c, true, false), key(0x53, c, false, true), key(0x53, n, false, false)),
            (Some(Act::Trim), None, None, None)
        );
        assert_eq!((key(0x43, cs, false, false), key(0x43, cs, true, false), key(0x43, cs, false, true)), (Some(Act::Picture), None, Some(Act::Picture)));
        assert_eq!((key(0x73, a, false, false), key(0x20, a, false, false)), (None, None), "Alt belongs to Windows");
        // the frame for phones
        assert_eq!((key(0x25, n, true, true), key(0x27, s, false, true)), (Some(Act::Slide(-2)), Some(Act::Slide(10))));
        assert_eq!((key(0x0D, n, false, true), key(0x1B, n, false, true), key(0x2E, n, false, true)), (Some(Act::PhonesSave), Some(Act::Back), None));
    }

    #[test]
    fn the_clips_beside() {
        let l = [1, 2, 3, 4, 5, 6];
        let even = |n: &i32| n % 2 == 0;
        assert_eq!((beside(&l, 1, 1, even), beside(&l, 1, -1, even), beside(&l, 5, 1, even)), (Some(&4), None, None));
        // it is no longer one of those shown: its neighbours are the same
        assert_eq!((beside(&l, 2, 1, even), beside(&l, 2, -1, even)), (Some(&4), Some(&2)));
    }

    #[test]
    fn words() {
        i18n::set("en");
        for (t, w) in [(0.0, "0:00.0"), (12.4, "0:12.4"), (59.999, "0:59.9"), (60.0, "1:00.0"), (3723.45, "1:02:03.4"), (-1.0, "0:00.0"), (f64::NAN, "0:00.0")]
        {
            assert_eq!(tenths(t), w);
        }
        for (t, w) in [(17.4, "17.4 s"), (7.0, "7.0 s"), (1.0, "1.0 s"), (60.0, "1:00.0"), (72.4, "1:12.4")] {
            assert_eq!(length(t), w);
        }
        let now = When { y: 2027, mo: 1, d: 1, h: 0, mi: 5, s: 0 };
        let at = |y, mo, d| moment(&When { y, mo, d, h: 21, mi: 4, s: 9 }, &now);
        assert_eq!((at(2027, 1, 1), at(2026, 12, 31), at(2026, 12, 30)), ("Today 21:04".into(), "Yesterday 21:04".into(), "December 30, 2026 21:04".into()));
        let leap = |a: (i64, u32, u32), b: (i64, u32, u32)| {
            let w = |(y, mo, d)| When { y, mo, d, ..Default::default() };
            day_number(&w(b)) - day_number(&w(a))
        };
        assert_eq!((leap((2028, 2, 28), (2028, 3, 1)), leap((2026, 2, 28), (2026, 3, 1)), leap((2026, 1, 1), (2027, 1, 1))), (2, 1, 365));
    }
}
