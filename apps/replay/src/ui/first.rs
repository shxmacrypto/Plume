//! The first start: what the app does, the key, how long, the microphone, and a trial. Nothing is captured before it is
//! finished. Its rows are those of the settings.

use super::{
    Core, LOGO, LOGO_KEY, Page, Where,
    settings::{Form, Hit, warn_ink},
};
use crate::{
    draw,
    i18n::{then, tr},
    pix,
};
use plume_ui::{
    Align, Btn, Canvas, Cursor, Cx, Event, Font, PaintCx, Pt, Rect,
    parts::{BTN_SMALL_H, PAGE_PAD, Role, St},
    rect,
};

/// How wide the page is at most.
const WIDE: f32 = 600.0;
const BTN: f32 = 36.0;
/// What the trial takes, in seconds.
const TRIAL: f32 = 5.0;
/// The time that goes, while the trial does.
const CLOCK: usize = 43;

#[derive(Default)]
pub struct First {
    form: Form,
    clock: bool,
    /// It was drawn once.
    shown: bool,
}

/// The seconds the trial still takes, and how far it is. None: its clip is about to be there.
fn left(gone: f32) -> Option<(u32, f32)> {
    (gone < TRIAL).then(|| ((TRIAL - gone).ceil() as u32, (gone / TRIAL).clamp(0.0, 1.0)))
}

impl First {
    /// The clock of the trial goes, or no longer.
    fn tick(&mut self, on: bool, core: &Core) {
        if on != self.clock {
            self.clock = on;
            core.win.timer(CLOCK, on.then_some(100));
        }
    }
}

impl Page for First {
    fn paint(&mut self, c: &mut Canvas, r: Rect, core: &mut Core, cx: &mut PaintCx) {
        // (the page the app opens with is not entered: what `enter` asks for, if the start was left half way)
        if !std::mem::replace(&mut self.shown, true) {
            self.form.enter(core);
        }
        self.form.begin(cx.w, cx.h, core);
        let t = core.theme.clone();
        let w = (r.w - 2.0 * PAGE_PAD).min(WIDE);
        let x = (r.x + (r.w - w) / 2.0).round();
        // (a small window: everything a little closer, so that nothing has to be scrolled)
        let small = r.h < 700.0;
        let gap = |large: f32, less: f32| if small { less } else { large };

        let begin = self.form.scroll.begin(r);
        let high = self.form.scroll.content;
        let mut y = begin + ((r.h - high) * 0.45).max(0.0).round();
        let start = y;
        y += gap(30.0, 14.0);

        let d = gap(72.0, 48.0);
        c.image(LOGO_KEY, rect(r.x + (r.w - d) / 2.0, y, d, d), 1.0, || pix::png_source(LOGO));
        y += d + gap(18.0, 8.0);

        let title = tr("Keep what just happened.");
        let q = rect(x, y, w, 36.0);
        draw::text(c, title, q, gap(28.0, 25.0), 700, t.t1, Align::Center);
        c.note(q, Role::Heading, title, St::default(), &"first");
        y += 36.0 + gap(6.0, 2.0);

        let words = tr("Plume Replay keeps the last moments of your game in memory. One key saves them as a clip.");
        // (on two lines: two of the same length, not a word alone under the first)
        let ww = if c.text_width(words, Font::Body) > w { w * 0.75 } else { w };
        let h = c.text_height(words, ww, Font::Body);
        c.text_center(words, rect(x + (w - ww) / 2.0, y, ww, h), Font::Body, t.t2);
        y += h + gap(24.0, 14.0);

        let rows = vec![self.form.row_key(core), self.form.row_length(core), self.form.row_mic(core, true), self.form.row_autostart(core)];
        y = self.form.card(c, core, (x, y, w), rows) + gap(14.0, 8.0);

        // where the clips go, small, and what is wrong with it
        let (path, lost) = self.form.folder(core);
        let change = Btn::new(tr("Change…"));
        let bw = c.btn_w(&change);
        let label = tr("The clips go to");
        let lw = c.text_width(label, Font::Small).ceil() + 6.0;
        let path = super::settings::middle(&path, w - 36.0 - lw - bw - 10.0, |s| c.text_width(s, Font::Small));
        c.text(label, rect(x + 18.0, y, lw, BTN_SMALL_H), Font::Small, t.t3, Align::Left);
        c.text(&path, rect(x + 18.0 + lw, y, w - 36.0 - lw - bw - 10.0, BTN_SMALL_H), Font::Small, t.t2, Align::Left);
        self.form.button(c, rect(x + w - 18.0 - bw, y, bw, BTN_SMALL_H), &change, Hit::Folder, false);
        y += BTN_SMALL_H;
        if let Some([what, meanwhile]) = lost {
            let why = then(what, meanwhile);
            let h = c.text_height(&why, w - 36.0, Font::Small);
            c.text_block(&why, rect(x + 18.0, y + 2.0, w - 36.0, h), Font::Small, warn_ink(&t));
            y += h + 2.0;
        }
        y += gap(6.0, 2.0);
        c.text(tr("Nothing is sent anywhere."), rect(x + 18.0, y, w - 36.0, 18.0), Font::Small, t.t3, Align::Left);
        y += 18.0 + gap(26.0, 12.0);

        // the trial says what it does before it is asked, and the time while it goes
        let trying = core.live.trying.map(|t| t.elapsed().as_secs_f32());
        match trying.map(left) {
            None => {
                let words = tr("The trial captures five seconds of this screen and of the sound, saves them as a clip and plays it.");
                let h = c.text_height(words, w, Font::Small);
                c.text_center(words, rect(x, y, w, h), Font::Small, t.t3);
                y += h.max(18.0);
            }
            Some(now) => {
                let (words, k) = match now {
                    Some((n, k)) => (crate::i18n::fill(tr("Capturing the screen: {} s"), &[&n.to_string()]), k),
                    // (the first picture took a moment to come: the last ones may still be on their way)
                    None => (tr("The clip is on its way…").to_string(), 1.0),
                };
                // (a little higher than the words they replace: the bar is not against the buttons)
                c.text(&words, rect(x, y - 5.0, w, 18.0), Font::Small, t.t2, Align::Center);
                c.progress(rect(x + (w - 220.0) / 2.0, y + 16.0, 220.0, 4.0), k, &"trial");
                y += 18.0;
            }
        }
        y += gap(14.0, 12.0);

        let (try_it, go) = (Btn::new(tr("Try it")), Btn::new(tr("Get started")).primary());
        let (a, b) = (c.btn_w(&try_it).max(120.0), c.btn_w(&go).max(120.0));
        let bx = (r.x + (r.w - a - b - 12.0) / 2.0).round();
        self.form.button(c, rect(bx, y, a, BTN), &try_it, Hit::Try, trying.is_some());
        self.form.button(c, rect(bx + a + 12.0, y, b, BTN), &go, Hit::Start, trying.is_some());
        y += BTN + gap(30.0, 12.0);

        self.form.scroll.end(c, y - start, "first");
        if high != y - start {
            // (its height was not known yet: it is put in the middle at the next image)
            cx.animate = true;
        }
        self.tick(trying.is_some(), core);
    }

    fn above(&mut self, c: &mut Canvas, w: f32, h: f32, _core: &mut Core) {
        self.form.above(c, w, h);
    }

    fn modal(&self) -> bool {
        self.form.modal()
    }

    fn event(&mut self, ev: &Event, core: &mut Core, cx: &mut Cx) {
        if matches!(ev, Event::Timer(CLOCK)) {
            // (a window put in the taskbar is not drawn: the clock stops here)
            self.tick(core.live.trying.is_some(), core);
            return cx.repaint();
        }
        self.form.event(ev, core, cx);
    }

    fn over(&self, p: Pt) -> Option<Cursor> {
        self.form.over(p)
    }

    fn enter(&mut self, _at: Where, core: &mut Core, _cx: &mut Cx) {
        self.form.enter(core);
    }

    fn leave(&mut self, core: &mut Core, cx: &mut Cx) {
        self.form.leave(core, cx);
        self.tick(false, core);
    }

    #[cfg(feature = "test-hook")]
    fn targets(&self) -> Vec<(String, Rect)> {
        self.form.targets()
    }

    #[cfg(feature = "test-hook")]
    fn describe(&self) -> serde_json::Value {
        self.form.describe()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_of_the_trial() {
        assert_eq!(left(0.0), Some((5, 0.0)));
        assert_eq!(left(4.2).map(|l| l.0), Some(1), "never 0 while it goes");
        assert_eq!(left(5.0), None);
    }
}
