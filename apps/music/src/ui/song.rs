//! "Song details" (the menu of a song, Alt + Enter): what is really heard of it (how the file is written, its rate, its
//! correction, the output), its tempo and its key, its shape, and what the person did with it. Nothing goes online.

use super::{
    App, Hit, Modal,
    recap::{date_text, duration_text, plays_text},
    wave::{Inks, Masks},
    with_app,
};
use crate::{
    art,
    facts::{self, Facts},
    history,
    i18n::{fill, tr},
    library::{Track, clock},
    wave::Shape,
    yt,
};
use plume_ui::{
    Align, Btn, Canvas, Color, Cx, Font, Role, St,
    parts::{self, BTN_H},
    rect,
};
use std::rc::Rc;

/// The card open.
#[derive(Clone, Debug)]
pub struct Card {
    key: String,
    /// None: being read; Some(None): its sound is not on this PC, or does not read.
    facts: Option<Option<Facts>>,
    shape: Option<Option<Rc<Shape>>>,
    /// From the listening history: the first time heard, and the seconds in all.
    first: Option<u64>,
    secs: u64,
    /// The name of the output the sound goes to.
    output: String,
}

/// "96 BPM · Am", "96 BPM", or nothing.
pub fn tempo_text(bpm: f32, tone: Option<u8>) -> String {
    let mut v = Vec::new();
    if bpm > 0.0 {
        v.push(format!("{bpm:.0} BPM"));
    }
    if let Some(k) = tone {
        v.push(crate::beat::key_name(k));
    }
    v.join(" · ")
}

/// The quiet word next to a song that never came out ("Unreleased", "Snippet", "Demo").
pub fn upload_label(t: &Track) -> Option<&'static str> {
    use crate::uploads::Kind;
    match t.upload.as_ref()?.kind {
        Kind::Unreleased => Some(tr("Unreleased")),
        Kind::Snippet => Some(tr("Snippet")),
        Kind::Demo => Some(tr("Demo")),
        _ => None,
    }
}

/// "34.2 MB" with the interface's decimal sign.
fn number(x: f64, digits: usize) -> String {
    let s = format!("{x:.digits$}");
    if matches!(plume_ui::lang::current().code(), "en" | "ja" | "zh") { s } else { s.replace('.', ",") }
}

fn quality(f: &Facts) -> String {
    let mut v = Vec::new();
    if f.rate > 0 {
        let k = f.rate as f64 / 1000.0;
        v.push(format!("{} kHz", number(k, if f.rate.is_multiple_of(1000) { 0 } else { 1 })));
    }
    if let Some(b) = f.bits {
        v.push(fill(tr("{n} bits"), &[&b.to_string()]));
    }
    match f.channels {
        0 => {}
        1 => v.push(tr("Mono").into()),
        2 => v.push(tr("Stereo").into()),
        n => v.push(fill(tr("{n} channels"), &[&n.to_string()])),
    }
    v.join(" · ")
}

impl App {
    /// The song "Song details" is about when nothing is picked: the one playing.
    pub(super) fn song_open_picked(&mut self, cx: &mut Cx) {
        let picked = if self.now_open { None } else { self.sel.and_then(|i| self.page_keys().get(i).cloned()) };
        if let Some(k) = picked.or_else(|| self.current().map(|t| t.key.clone())) {
            self.song_open(&k, cx);
        }
    }

    pub fn song_open(&mut self, key: &str, cx: &mut Cx) {
        let Some(t) = self.lib.tracks.get(key).cloned() else { return };
        let (mut first, mut secs) = (None, 0);
        if self.set.history {
            let h = self.history();
            for p in h.plays.iter().filter(|p| h.song(p).key == t.key) {
                first.get_or_insert(p.at);
                secs += p.heard as u64;
            }
        }
        self.modal = Some(Modal::Song(Box::new(Card { key: t.key.clone(), facts: None, shape: None, first, secs, output: String::new() })));
        self.edit_for = None;
        let sender = self.win.sender();
        let now_out = self.st.output.clone();
        std::thread::spawn(move || {
            crate::viz::quietly();
            let file = t.path.clone().filter(|p| t.local() && p.is_file()).or_else(|| yt::cached(&t));
            let f = file.as_deref().and_then(|p| facts::read(p).map_err(|e| crate::clip::log(format!("facts of {}: {e}", t.key))).ok());
            let out = now_out.and_then(|id| crate::devices::list().into_iter().find(|o| o.id == id)).map(|o| o.name).unwrap_or_default();
            let key = t.key.clone();
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h)
                    && let Some(Modal::Song(c)) = &mut app.modal
                    && c.key == key
                {
                    (c.facts, c.output) = (Some(f), out);
                    cx.repaint();
                }
            });
            // (its shape after: a song never played is read whole for it, about a second)
            let shape = crate::wave::kept(&t).or_else(|| crate::wave::of(&t, file.as_deref()?, || true).ok());
            sender.send(move |h, cx| {
                let Some(app) = with_app(h) else { return };
                if let Some(s) = &shape {
                    app.tempo_learned(&t.key, s.bpm, s.key);
                }
                if let Some(Modal::Song(c)) = &mut app.modal
                    && c.key == t.key
                {
                    c.shape = Some(shape.map(Rc::new));
                    cx.repaint();
                }
            });
        });
        cx.repaint();
    }

    /// The tempo and the key estimated from a song's sound are kept with it (to sort by them, for the smart playlists).
    pub(super) fn tempo_learned(&mut self, key: &str, bpm: f32, tone: Option<u8>) {
        if let Some(t) = self.lib.tracks.get_mut(key)
            && (t.bpm, t.tone) != (bpm, tone)
        {
            (t.bpm, t.tone) = (bpm, tone);
            self.lib.dirty = true;
        }
    }

    /// Where the sound of a song comes from.
    fn song_source(&self, t: &Track) -> String {
        if t.local() {
            tr("A file on this PC").into()
        } else if t.yt.is_some() {
            if yt::cached(t).is_some() { tr("YouTube Music, kept on this PC") } else { "YouTube Music" }.into()
        } else {
            "SoundCloud".into()
        }
    }

    fn song_lines(&self, card: &Card, t: &Track) -> [Vec<(&'static str, String)>; 2] {
        let playing = self.cur.as_ref().is_some_and(|c| c.1 == t.key);
        let wait = || "…".to_string();
        let mut sound = vec![(tr("Source"), self.song_source(t))];
        if let Some(u) = &t.upload {
            for (label, what) in [(tr("Uploaded by"), &u.by), (tr("Title on YouTube"), &u.said), (tr("Produced by"), &u.prod)] {
                if !what.is_empty() {
                    sound.push((label, what.clone()));
                }
            }
        }
        match &card.facts {
            None => sound.extend([(tr("Format"), wait()), (tr("Quality"), wait())]),
            Some(None) => sound.push((tr("Format"), tr("Known once the song has played").into())),
            Some(Some(f)) => {
                if !f.kind.is_empty() {
                    sound.push((tr("Format"), if f.whole { format!("{} · {}", f.kind, tr("lossless")) } else { f.kind.into() }));
                }
                sound.push((tr("Quality"), quality(f)));
                let size = fill(tr("{n} MB"), &[&number(f.bytes as f64 / 1_048_576.0, 1)]);
                sound.push((tr("Bit rate"), if f.kbps > 0 { format!("{} kbit/s · {size}", f.kbps) } else { size }));
            }
        }
        let gain = self.gain(t);
        let gain = if !self.set.normalize || gain.abs() < 0.05 {
            tr("As it is").to_string()
        } else {
            format!("{}{} dB", if gain > 0.0 { "+" } else { "−" }, number(gain.abs() as f64, 1))
        };
        sound.push((tr("Volume correction"), gain));
        if playing {
            sound.push((tr("Equalizer"), if self.set.eq_on { tr("On") } else { tr("Off") }.into()));
            let rate = if self.st.rate > 0 {
                format!("{} kHz", number(self.st.rate as f64 / 1000.0, if self.st.rate.is_multiple_of(1000) { 0 } else { 1 }))
            } else {
                String::new()
            };
            let to: Vec<String> = [card.output.clone(), rate].into_iter().filter(|s| !s.is_empty()).collect();
            if !to.is_empty() {
                sound.push((tr("Play on"), to.join(" · ")));
            }
        }
        let shape = card.shape.as_ref();
        let (bpm, tone) = shape.and_then(|s| s.as_ref()).map_or((t.bpm, t.tone), |s| (s.bpm, s.key));
        let known = |s: String| match (s.is_empty(), shape) {
            (false, _) => s,
            (true, None) => wait(),
            // (a song read, and nothing clear in it; or a song whose sound is not here)
            (true, Some(Some(_))) => tr("Not clear").into(),
            (true, Some(None)) => tr("Known once the song has played").into(),
        };
        let date = |at: u64| date_text((at as i64 + history::local_offset(at)).div_euclid(86_400), "d MMMM yyyy");
        let mut mine = vec![
            (tr("Tempo"), known(if bpm > 0.0 { fill(tr("About {n} BPM"), &[&format!("{bpm:.0}")]) } else { String::new() })),
            (tr("Key"), known(tone.map(crate::beat::key_name).unwrap_or_default())),
            (tr("Plays"), if t.plays == 0 { tr("Not played yet").into() } else { plays_text(t.plays as usize) }),
        ];
        if card.secs >= 60 {
            mine.push((tr("Time listened"), duration_text(card.secs)));
        }
        if let Some(at) = card.first {
            mine.push((tr("First heard"), date(at)));
        }
        if t.last > 0 {
            mine.push((tr("Last heard"), date(t.last)));
        }
        if t.added > 0 {
            mine.push((tr("Added on"), date(t.added)));
        }
        [sound, mine]
    }

    pub fn paint_song(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some(Modal::Song(card)) = self.modal.clone() else { return };
        let veil = c.veil(w, h, &"dialog");
        self.hits.add(rect(0.0, 0.0, w, h), Hit::Nothing);
        let Some(t) = self.lib.tracks.get(&card.key).cloned() else { return };
        let p = self.pal.clone();
        const PIC: f32 = 156.0;
        const LINE: f32 = 27.0;
        let mw = (w - 80.0).min(760.0);
        let iw = mw - 56.0;
        let [sound, mine] = self.song_lines(&card, &t);
        let rows = sound.len().max(mine.len());
        let mh = 28.0 + PIC + 22.0 + 28.0 + rows as f32 * LINE + 18.0 + BTN_H + 24.0;
        let b = self.dialog(c, w, h, mw, mh, veil);
        #[cfg(feature = "test-hook")]
        {
            self.modal_texts.1 = b;
        }
        let x = b.x + 28.0;
        let y = b.y + 28.0;
        let src = art::source(&t);
        self.cover(c, src.as_deref(), rect(x, y, PIC, PIC), 12.0, 400);
        // its names, and its shape under them
        let (tx, tw) = (x + PIC + 24.0, iw - PIC - 24.0);
        let title = rect(tx, y - 2.0, tw, 30.0);
        c.text(&t.title, title, Font::Large, p.t1, Align::Left);
        c.note(title, Role::Heading, &t.title, St::default(), &"dialog title");
        if c.text_width(&t.title, Font::Large) > tw {
            c.tip(title, &t.title, &"song title");
        }
        c.text(&t.artist, rect(tx, y + 30.0, tw, 22.0), Font::Body, p.t2, Align::Left);
        let kind = upload_label(&t).map(String::from).unwrap_or_default();
        let album: Vec<String> =
            [kind, t.album.clone(), if t.year > 0 { t.year.to_string() } else { String::new() }].into_iter().filter(|s| !s.is_empty()).collect();
        c.text(&album.join(" · "), rect(tx, y + 52.0, tw, 20.0), Font::Small, p.t2, Align::Left);
        let bars = rect(tx, y + 84.0, tw, 48.0);
        let accent = parts::readable(p.accent, p.solid);
        let playing = self.cur.as_ref().is_some_and(|x| x.1 == t.key);
        let (pos, dur) = if playing { self.shown_position() } else { (0.0, t.dur) };
        match card.shape.as_ref() {
            Some(Some(s)) if s.heard() => {
                let v = if dur > 0.0 { (pos / dur) as f32 } else { 0.0 };
                let k = if self.reduced() { 1.0 } else { c.ease_from(&("song shape", &t.key), 0, 0.0, 1.0, 0.4) };
                let mut masks: Masks = std::mem::take(&mut self.song_masks);
                masks.draw(c, art::key(&t.key), s, bars, v, None, k, &Inks { rest: p.t1.fade(0.3), heard: accent, ahead: Color::hex(0) });
                self.song_masks = masks;
            }
            // (being read, or none: the line it will rise from)
            _ => c.fill_round(rect(bars.x, bars.y + bars.h / 2.0 - 1.0, bars.w, 2.0), 1.0, p.t1.fade(0.16)),
        }
        if dur > 0.0 {
            let end = rect(tx, y + 136.0, tw, 18.0);
            c.text(&clock(dur), end, Font::Small, p.t3, Align::Right);
            if playing {
                c.text(&clock(pos), end, Font::Small, p.t3, Align::Left);
            }
        }
        // the two columns
        let y = y + PIC + 22.0;
        let col = (iw - 32.0) / 2.0;
        for (i, (head, lines)) in [(tr("The sound"), sound), (tr("The song and you"), mine)].into_iter().enumerate() {
            let cx_ = x + i as f32 * (col + 32.0);
            let hr = rect(cx_, y, col, 22.0);
            c.text(head, hr, Font::BodyBold, p.t1, Align::Left);
            c.note(hr, Role::Heading, head, St::default(), &("song column", i));
            let lw = lines.iter().map(|l| c.text_width(l.0, Font::Small)).fold(0.0, f32::max).min(col * 0.45) + 14.0;
            for (j, (label, value)) in lines.iter().enumerate() {
                let r = rect(cx_, y + 28.0 + j as f32 * LINE, col, LINE);
                if j > 0 {
                    c.hline(r.x, r.y, r.w, p.line);
                }
                c.text(label, rect(r.x, r.y, lw, r.h), Font::Small, p.t2, Align::Left);
                let vr = rect(r.x + lw, r.y, r.w - lw, r.h);
                c.text(value, vr, Font::Body, p.t1, Align::Left);
                let whole = format!("{label}: {value}");
                if c.text_width(value, Font::Body) > vr.w {
                    c.note_tip(r, Role::Text, &whole, St::default(), &("song line", i, j));
                } else {
                    c.note(r, Role::Text, &whole, St::default(), &("song line", i, j));
                }
                self.lay("song_line", value, vr, 0.0);
            }
        }
        let by = b.bottom() - 24.0 - BTN_H;
        let close = Btn::new(tr("Close")).primary();
        let bw = c.btn_w(&close);
        self.button(c, rect(b.right() - 28.0 - bw, by, bw, BTN_H), &close, Hit::ModalOk);
        c.text(tr("Tempo and key are estimated on this PC."), rect(x, by, iw - bw - 20.0, BTN_H), Font::Small, p.t2, Align::Left);
    }
}

/// For the tests: the card open, in words.
#[cfg(feature = "test-hook")]
pub fn hook(app: &App) -> serde_json::Value {
    let Some(Modal::Song(card)) = &app.modal else { return serde_json::Value::Null };
    let Some(t) = app.lib.tracks.get(&card.key) else { return serde_json::Value::Null };
    let [sound, mine] = app.song_lines(card, t);
    serde_json::json!({ "key": card.key, "read": card.facts.is_some(), "shape": card.shape.as_ref().map(|s| s.is_some()), "sound": sound, "mine": mine })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_said_of_a_file() {
        crate::i18n::set("en");
        let f = Facts { kind: "FLAC", whole: true, rate: 44_100, bits: Some(16), channels: 2, kbps: 900, bytes: 1 };
        assert_eq!(quality(&f), "44.1 kHz · 16 bits · Stereo");
        assert_eq!(quality(&Facts { rate: 48_000, bits: None, channels: 1, ..f.clone() }), "48 kHz · Mono");
        assert_eq!(quality(&Facts { channels: 6, ..f }), "44.1 kHz · 16 bits · 6 channels");
        assert_eq!(tempo_text(95.6, Some(21)), "96 BPM · Am");
        assert_eq!(tempo_text(0.0, None), "");
    }
}
