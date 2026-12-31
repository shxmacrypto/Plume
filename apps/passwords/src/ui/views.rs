//! The generator, the security report and the settings.

use super::{App, Hit, Modal, Pick, draw, draw::ic, kind_name, strength_name};
use crate::{
    generator::{self, MAX_LEN, MAX_WORDS, MIN_LEN, MIN_WORDS},
    i18n::{fill, tf, tr},
    settings::{AUTOLOCK, CLEAR, HOTKEYS},
    sys,
};
use plume_ui::{
    Align, Btn, Canvas, Color, Cx, Font, Rect, icons,
    icons::Icon,
    parts::{self, BTN_H, PAGE_PAD},
    rect,
};
use zeroize::Zeroize;

const SEPARATORS: [&str; 4] = ["-", ".", "_", " "];

/// What sits on the right of a settings row.
enum Ctl {
    Toggle(bool, Hit),
    Choices(Vec<String>, usize, &'static str),
    Button(&'static str, Option<&'static Icon>, Hit),
    Slider(f32, &'static str),
    /// A drop-down: the current choice and a chevron; a click opens its list.
    Drop(String, Hit),
}

/// The language setting's choices: "system" (Plume's or Windows' language), then every language of Plume under its
/// own name.
pub fn lang_choices() -> Vec<(&'static str, &'static str)> {
    std::iter::once(("system", tr("System"))).chain(plume_ui::lang::ALL.iter().map(|l| (l.1, l.2))).collect()
}

/// Where the setting is in `lang_choices`: a code of Plume's languages, anything else is "system" (0).
pub fn lang_index(setting: &str) -> usize {
    plume_ui::lang::ALL.iter().position(|l| l.1 == setting).map_or(0, |i| i + 1)
}

struct Row {
    label: String,
    sub: String,
    ctl: Ctl,
}

fn row(label: &str, sub: &str, ctl: Ctl) -> Row {
    Row { label: label.to_string(), sub: sub.to_string(), ctl }
}

impl App {
    /// Width of a row's control.
    fn ctl_w(&mut self, c: &mut Canvas, ctl: &Ctl) -> f32 {
        match ctl {
            Ctl::Toggle(..) => parts::TOGGLE_W,
            Ctl::Choices(labels, ..) => {
                let refs: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
                c.choices_w(&refs)
            }
            Ctl::Button(label, icon, _) => c.btn_w(&Btn { icon: *icon, ..Btn::new(label) }),
            Ctl::Slider(..) => 260.0,
            Ctl::Drop(label, _) => c.drop_w(label),
        }
    }

    /// Rows in a card: the label (and a line under it) on the left, the control on the right. Returns the y under the
    /// card.
    fn rows_card(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, rows: Vec<Row>) -> f32 {
        let t = self.t.clone();
        let (ix, iw) = (x + 18.0, w - 36.0);
        // each row: its control's width, the room left for its words, and the height of the line under its name (a long
        // one wraps: the row grows, never cut)
        let sizes: Vec<(f32, f32, f32)> = rows
            .iter()
            .map(|r| {
                let cw = self.ctl_w(c, &r.ctl).min(iw * 0.68);
                let lw = iw - cw - 20.0;
                let sh = if r.sub.is_empty() { 0.0 } else { c.text_height(&r.sub, lw, Font::Small).max(18.0) };
                (cw, lw, sh)
            })
            .collect();
        let hs: Vec<f32> = rows.iter().zip(&sizes).map(|(r, s)| if r.sub.is_empty() { 50.0 } else { (42.0 + s.2).max(60.0) }).collect();
        let total: f32 = hs.iter().sum();
        c.card(rect(x, y, w, total));
        let mut ry = y;
        for (k, ((r, h), (cw, lw, sh))) in rows.into_iter().zip(hs).zip(sizes).enumerate() {
            if k > 0 {
                c.hline(ix, ry, iw, t.sep);
            }
            if r.sub.is_empty() {
                c.text(&r.label, rect(ix, ry, lw, h), Font::Body, t.t1, Align::Left);
            } else {
                let ty = ry + (h - 20.0 - sh) / 2.0;
                c.text(&r.label, rect(ix, ty, lw, 20.0), Font::Body, t.t1, Align::Left);
                c.text_block(&r.sub, rect(ix, ty + 21.0, lw, sh), Font::Small, t.t3);
                #[cfg(feature = "test-hook")]
                {
                    let need = c.text_height(&r.sub, lw, Font::Small);
                    self.subs_drawn.push((r.sub.clone(), rect(ix, ty + 21.0, lw, sh), need, rect(ix, ry, iw, h), ix + iw - cw));
                }
            }
            let place = rect(ix + iw - cw, ry, cw, h);
            let q = place.centered(cw, BTN_H);
            match r.ctl {
                Ctl::Toggle(on, hit) => {
                    c.toggle(place, &r.label, self.st(&hit).on(on), &hit);
                    // (the whole row turns it)
                    self.hit(rect(ix, ry, iw, h), hit);
                }
                Ctl::Choices(labels, cur, name) => {
                    let refs: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
                    let ids = (0..refs.len()).map(|i| Hit::Choice(name, i)).collect();
                    self.choices(c, q, &refs, cur, ids);
                }
                Ctl::Button(label, icon, hit) => {
                    let name = format!("{}: {}", r.label, label.trim_end_matches('…'));
                    self.button(c, q, &Btn { icon, ..Btn::new(label) }.named(&name), false, hit);
                }
                Ctl::Slider(v, name) => {
                    let hit = Hit::Slider(name);
                    let mut st = self.st(&hit);
                    st.down |= self.drag.is_some_and(|d| d.0 == name);
                    c.slider(q, &r.label, "", v, st, &hit);
                    // (where the knob runs)
                    self.hit(q.inset_xy(8.0, 0.0), hit);
                }
                Ctl::Drop(label, hit) => {
                    c.drop(q, &r.label, &label, self.st(&hit).on(self.menu_lang), &hit);
                    self.hit(q, hit);
                }
            }
            ry += h;
        }
        y + total + 24.0
    }

    /// A page that scrolls under its title. Returns the area, where its content starts, and its width.
    fn begin_page(&mut self, c: &mut Canvas, r: Rect, title: &str, sub: &str, width: f32) -> (Rect, f32, f32) {
        let w = (r.w - 2.0 * PAGE_PAD).min(width);
        let top = c.page_title(r.x + PAGE_PAD, r.y, w, title, sub);
        let area = rect(r.x, top, r.w, r.bottom() - top);
        self.sight = Some(area);
        c.clip(area);
        (area, area.y - self.page_scroll, w)
    }

    pub fn set_slider(&mut self, name: &str, v: f32) {
        let g = &mut self.set.generator;
        match name {
            "length" => g.length = MIN_LEN + ((MAX_LEN - MIN_LEN) as f32 * v).round() as u32,
            "words" => g.words = MIN_WORDS + ((MAX_WORDS - MIN_WORDS) as f32 * v).round() as u32,
            _ => return,
        }
        self.regenerate();
    }

    pub fn regenerate(&mut self) {
        self.generated.zeroize();
        *self.generated = generator::generate(&self.set.generator);
    }

    // ───────────────────────── generator ─────────────────────────

    pub fn paint_generator(&mut self, c: &mut Canvas, r: Rect) {
        let t = self.t.clone();
        let (area, mut y, w) = self.begin_page(c, r, tr("Generator"), tr("Strong passwords and passphrases, made on this PC."), 720.0);
        let x = r.x + PAGE_PAD;
        let g = self.set.generator.clone();
        // the result
        let card = rect(x, y, w, 144.0);
        c.card(card);
        let pw = self.generated.clone();
        let size = match pw.chars().count() {
            n if n > 40 => 15.0,
            n if n > 26 => 18.0,
            _ => 22.0,
        };
        c.secret(|c| draw::text(c, &pw, rect(x + 18.0, y + 16.0, w - 36.0, 40.0), size, 600, t.t1, Align::Left, true));
        let (_, bits) = generator::strength(&pw);
        let gb = generator::generator_bits(&g);
        self.strength_bar(c, x + 18.0, y + 62.0, 300.0, &pw);
        let words = fill(tr("{n} bits of randomness"), &[&format!("{:.0}", gb.min(bits.max(gb)))]);
        c.text(&words, rect(x + 336.0, y + 60.0, w - 354.0, 20.0), Font::Small, t.t3, Align::Left);
        let bx = self.button_at(c, x + 18.0, y + 94.0, BTN_H, &Btn::new(tr("Copy")).icon(&icons::COPY).primary(), false, Hit::Gen("copy"));
        self.button_at(c, bx + 10.0, y + 94.0, BTN_H, &Btn::new(tr("New")).icon(&icons::RELOAD), false, Hit::Gen("new"));
        y = card.bottom() + 24.0;
        // the options
        let mut rows = vec![row(tr("Kind"), "", Ctl::Choices(vec![tr("Password").into(), tr("Passphrase").into()], g.passphrase as usize, "genmode"))];
        if g.passphrase {
            let v = (g.words - MIN_WORDS) as f32 / (MAX_WORDS - MIN_WORDS) as f32;
            rows.push(row(&fill(tr("Words: {n}"), &[&g.words.to_string()]), "", Ctl::Slider(v, "words")));
            let cur = SEPARATORS.iter().position(|s| *s == g.separator).unwrap_or(0);
            rows.push(row(tr("Between the words"), "", Ctl::Choices(vec!["-".into(), ".".into(), "_".into(), tr("space").into()], cur, "sep")));
            rows.push(row(tr("Capital letters"), "", Ctl::Toggle(g.capitalize, Hit::Gen("capitalize"))));
            rows.push(row(tr("Add a digit"), "", Ctl::Toggle(g.number, Hit::Gen("number"))));
        } else {
            let v = (g.length - MIN_LEN) as f32 / (MAX_LEN - MIN_LEN) as f32;
            rows.push(row(&fill(tr("Length: {n}"), &[&g.length.to_string()]), "", Ctl::Slider(v, "length")));
            rows.push(row(tr("Capital letters (A-Z)"), "", Ctl::Toggle(g.upper, Hit::Gen("upper"))));
            rows.push(row(tr("Small letters (a-z)"), "", Ctl::Toggle(g.lower, Hit::Gen("lower"))));
            rows.push(row(tr("Digits (0-9)"), "", Ctl::Toggle(g.digits, Hit::Gen("digits"))));
            rows.push(row(tr("Symbols (!@#$…)"), "", Ctl::Toggle(g.symbols, Hit::Gen("symbols"))));
            rows.push(row(tr("Leave out look-alikes (0 O, 1 l I)"), "", Ctl::Toggle(g.no_lookalikes, Hit::Gen("lookalikes"))));
        }
        y = self.rows_card(c, x, y, w, rows);
        self.end_page(c, area, y);
    }

    // ───────────────────────── report ─────────────────────────

    /// A card of items of the report: each with its user name, a word on the right, and a press to open it.
    fn report_card(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, items: &[(String, Option<(&str, Color)>)]) -> f32 {
        let t = self.t.clone();
        const ROW: f32 = 48.0;
        let card = c.rows_card(x, y, w, items.len(), ROW);
        for (k, (id, right)) in items.iter().enumerate() {
            let Some(mut e) = self.entry(id).cloned() else { continue };
            let r = rect(x, y + k as f32 * ROW, w, ROW);
            let line = rect(r.x + 5.0, r.y + 4.0, r.w - 10.0, ROW - 8.0);
            let hit = Hit::Open(id.clone());
            c.row(line, &e.title, self.st(&hit), &hit);
            self.hit(line, hit);
            let (ix, iw) = (x + 18.0, w - 36.0);
            c.text(&e.title, rect(ix, r.y, iw * 0.4, ROW), Font::BodyBold, t.t1, Align::Left);
            c.text(&e.username, rect(ix + iw * 0.42, r.y, iw * 0.34, ROW), Font::Body, t.t3, Align::Left);
            if let Some((word, col)) = right {
                let ink = self.readable(*col);
                c.text(word, rect(ix + iw * 0.76, r.y, iw * 0.24 - 24.0, ROW), Font::SmallBold, ink, Align::Right);
            }
            c.icon(&icons::CHEVRON_RIGHT, rect(ix + iw - 14.0, r.y + (ROW - 14.0) / 2.0, 14.0, 14.0), t.t3);
            e.wipe();
        }
        card.bottom()
    }

    pub fn paint_report(&mut self, c: &mut Canvas, r: Rect) {
        let t = self.t.clone();
        if self.report.is_none() {
            self.compute_report();
        }
        let (weak, reused) = self.report.clone().unwrap_or_default();
        let sub = tr("Passwords that are easy to guess, and passwords used for more than one site.");
        let (area, mut y, w) = self.begin_page(c, r, tr("Security report"), sub, 760.0);
        let x = r.x + PAGE_PAD;
        let reused_n: usize = reused.iter().map(|g| g.len()).sum();
        let mut no_2fa: Vec<(String, String)> = self
            .vault
            .data
            .entries
            .iter()
            .filter(|e| e.kind == crate::vault::Kind::Login && !e.has_code())
            .map(|e| (e.title.to_lowercase(), e.id.clone()))
            .collect();
        no_2fa.sort();
        // the three counts are the choice of what is listed under them; the first that has something, to begin with
        let counts = [weak.len(), reused_n, no_2fa.len()];
        let tab = self.report_tab.unwrap_or_else(|| counts.iter().position(|n| *n > 0).unwrap_or(0));
        let tiles = [(tr("Weak passwords"), t.orange, &ic::WARN), (tr("Reused passwords"), t.red, &ic::REPEAT), (tr("Logins without 2FA"), t.t2, &ic::CLOCK)];
        let tw = (w - 24.0) / 3.0;
        for (k, (label, col, icon)) in tiles.into_iter().enumerate() {
            let n = counts[k];
            let tile = rect(x + k as f32 * (tw + 12.0), y, tw, 88.0);
            let hit = Hit::Choice("report", k);
            c.card_pick(tile, &format!("{label}: {n}"), self.st(&hit).on(k == tab), &hit);
            self.hit(tile, hit);
            c.text(&n.to_string(), rect(tile.x + 18.0, tile.y + 14.0, tw - 60.0, 32.0), Font::Hero, t.t1, Align::Left);
            c.icon(if n == 0 { &icons::CHECK } else { icon }, rect(tile.right() - 36.0, tile.y + 18.0, 18.0, 18.0), if n == 0 { t.green } else { col });
            c.text(label, rect(tile.x + 18.0, tile.y + 50.0, tw - 36.0, 22.0), Font::Body, t.t2, Align::Left);
        }
        y += 88.0 + 24.0;
        if counts[tab] == 0 {
            let card = rect(x, y, w, 60.0);
            c.card(card);
            c.icon(&ic::SHIELD, rect(x + 18.0, y + 20.0, 20.0, 20.0), t.green);
            let words =
                if counts[0] + counts[1] == 0 { tr("All good: no weak or reused passwords.") } else { tf("Nothing to fix here.", "Rien à corriger ici.") };
            c.text(words, rect(x + 50.0, y, w - 68.0, 60.0), Font::Body, t.t1, Align::Left);
            y = card.bottom();
        } else if tab == 0 {
            let items: Vec<(String, Option<(&str, Color)>)> =
                weak.iter().map(|(id, s)| (id.clone(), Some((strength_name(generator::Strength(*s)), if *s == 0 { t.red } else { t.orange })))).collect();
            y = self.report_card(c, x, y, w, &items);
        } else if tab == 1 {
            for group in &reused {
                c.text(&fill(tr("Same password, {n} items"), &[&group.len().to_string()]), rect(x, y, w, 20.0), Font::BodyBold, t.t2, Align::Left);
                let items: Vec<_> = group.iter().map(|id| (id.clone(), None)).collect();
                y = self.report_card(c, x, y + 26.0, w, &items) + 16.0;
            }
        } else {
            let items: Vec<_> = no_2fa.into_iter().map(|(_, id)| (id, None)).collect();
            y = self.report_card(c, x, y, w, &items);
        }
        self.end_page(c, area, y + 24.0);
    }

    // ───────────────────────── the bin ─────────────────────────

    pub fn paint_bin(&mut self, c: &mut Canvas, r: Rect) {
        let t = self.t.clone();
        let (area, mut y, w) = self.begin_page(c, r, tr("Bin"), tr("What you delete stays here 30 days, then goes for good."), 760.0);
        let x = r.x + PAGE_PAD;
        const ROW: f32 = 60.0;
        let mut items = self.vault.data.bin.clone();
        if items.is_empty() {
            let card = rect(x, y, w, 60.0);
            c.card(card);
            c.text(tr("The bin is empty."), rect(x + 18.0, y, w - 36.0, 60.0), Font::Body, t.t2, Align::Left);
            y = card.bottom();
        } else {
            let b = Btn::new(tr("Empty the bin")).icon(&icons::TRASH);
            self.button_at(c, x, y, BTN_H, &b, false, Hit::EmptyBin);
            y += BTN_H + 16.0;
            let card = c.rows_card(x, y, w, items.len(), ROW);
            for (k, e) in items.iter_mut().enumerate() {
                let ry = y + k as f32 * ROW;
                let bin = Btn::round(&icons::TRASH, tr("Delete for good"));
                let bx = self.button_left_of(c, x + w - 18.0, ry, ROW, &bin, false, Hit::Purge(e.id.clone()));
                let words = tr("Put back");
                let said = format!("{words}: {}", e.title);
                let back = Btn::new(words).named(&said);
                let bx = self.button_left_of(c, bx - 6.0, ry, ROW, &back, false, Hit::PutBack(e.id.clone()));
                let tw = bx - x - 34.0;
                c.text(&e.title, rect(x + 18.0, ry + 10.0, tw, 20.0), Font::BodyBold, t.t1, Align::Left);
                let mut sub = kind_name(e.kind).to_string();
                if !e.username.is_empty() {
                    sub = format!("{sub}  ·  {}", e.username);
                }
                sub = format!("{sub}  ·  {}", fill(tr("Deleted {d}"), &[&super::paint::day(e.deleted)]));
                c.text(&sub, rect(x + 18.0, ry + 31.0, tw, 18.0), Font::Small, t.t3, Align::Left);
                e.wipe();
            }
            y = card.bottom();
        }
        self.end_page(c, area, y + 24.0);
    }

    // ───────────────────────── settings ─────────────────────────

    pub fn paint_settings(&mut self, c: &mut Canvas, r: Rect) {
        let t = self.t.clone();
        let (area, mut y, w) = self.begin_page(c, r, tr("Settings"), "", 820.0);
        let x = r.x + PAGE_PAD;
        let s = self.set.clone();

        y = c.group_title(x, y, w, tr("Security"));
        let autolock: Vec<String> = AUTOLOCK
            .iter()
            .map(|m| {
                if *m == 0 {
                    tr("Never").to_string()
                } else if *m >= 60 {
                    format!("{} h", m / 60)
                } else {
                    format!("{m} min")
                }
            })
            .collect();
        let clear: Vec<String> = CLEAR.iter().map(|s| if *s >= 60 { format!("{} min", s / 60) } else { format!("{s} s") }).collect();
        let hello_sub = if self.hello_ok {
            tr("Face, fingerprint or PIN instead of the master password. Less safe: a program running as you could open the vault without either.")
        } else {
            tr("Not set up on this PC")
        };
        let rows = vec![
            row(
                tr("Lock after"),
                tr("Without using Plume Passwords"),
                Ctl::Choices(autolock, AUTOLOCK.iter().position(|m| *m == s.autolock_min).unwrap_or(2), "autolock"),
            ),
            row(tr("Lock when Windows locks"), "", Ctl::Toggle(s.lock_on_windows_lock, Hit::Toggle("winlock"))),
            row(
                tr("Clear the clipboard after"),
                tr("Copied secrets also stay out of the clipboard history"),
                Ctl::Choices(clear, CLEAR.iter().position(|v| *v == s.clear_clipboard_s).unwrap_or(1), "clear"),
            ),
            row(tr("Unlock with Windows Hello"), hello_sub, Ctl::Toggle(self.hello_on, Hit::Toggle("hello"))),
            row(tr("Master password"), tr("It cannot be recovered if you forget it"), Ctl::Button(tr("Change…"), None, Hit::Action("password"))),
        ];
        y = self.rows_card(c, x, y, w, rows);

        y = c.group_title(x, y, w, tr("Auto-type"));
        let sub = if self.hotkey_ok || !s.autotype {
            tr("Types the user name, Tab and the password into the window in front")
        } else {
            tr("Another program uses this shortcut: choose another one")
        };
        // the one chosen writes a letter on this keyboard: which one is used instead, and why
        let instead = match self.hotkey_writes {
            Some(c) => fill(
                tr("{a} writes “{c}” on your keyboard: {b} is used instead"),
                &[HOTKEYS[s.hotkey.min(HOTKEYS.len() - 1)].0, &c.to_string(), HOTKEYS[self.hotkey_used].0],
            ),
            None => String::new(),
        };
        let keys: Vec<String> = HOTKEYS.iter().map(|h| h.0.to_string()).collect();
        let rows = vec![
            row(tr("Auto-type shortcut"), sub, Ctl::Toggle(s.autotype, Hit::Toggle("autotype"))),
            row(tr("Shortcut"), &instead, Ctl::Choices(keys, self.hotkey_used, "hotkey")),
            row(tr("Press Enter after the password"), "", Ctl::Toggle(s.autotype_enter, Hit::Toggle("enter"))),
        ];
        y = self.rows_card(c, x, y, w, rows);

        y = c.group_title(x, y, w, tr("Your data"));
        let rows = vec![
            row(
                tr("Import passwords"),
                tr("A CSV file from a browser or another password manager"),
                Ctl::Button(tr("Import…"), Some(&ic::IMPORT), Hit::Action("import")),
            ),
            row(
                tr("Encrypted backup"),
                tr("A copy of the vault that opens with your master password"),
                Ctl::Button(tr("Export…"), Some(&ic::EXPORT), Hit::Action("export")),
            ),
            row(tr("Restore a backup"), tr("Adds the items of a backup to this vault"), Ctl::Button(tr("Restore…"), Some(&ic::IMPORT), Hit::Action("restore"))),
            row(
                tf("Move to another password manager", "Passer à un autre gestionnaire de mots de passe"),
                tf(
                    "A CSV file that browsers and other password managers read. It is not encrypted.",
                    "Un fichier CSV que lisent les navigateurs et les autres gestionnaires. Il n'est pas chiffré.",
                ),
                Ctl::Button(tr("Export…"), Some(&ic::EXPORT), Hit::Action("csv")),
            ),
            row(
                tr("Automatic copies"),
                tr("On the first change of a day, the vault as it was is kept, encrypted. The last 10 stay on this PC."),
                Ctl::Button(tr("Go back…"), Some(&icons::RELOAD), Hit::Action("copies")),
            ),
        ];
        y = self.rows_card(c, x, y, w, rows);

        y = c.group_title(x, y, w, tr("App"));
        let rows = vec![
            row(tr("Keep running near the clock"), tr("Closing the window keeps auto-type working"), Ctl::Toggle(s.keep_running, Hit::Toggle("keep"))),
            row(tr("Start with Windows"), "", Ctl::Toggle(self.autostart, Hit::Toggle("autostart"))),
            row(
                tr("Theme"),
                "",
                Ctl::Choices(
                    vec![tr("System").into(), tr("Dark").into(), tr("Light").into()],
                    ["system", "dark", "light"].iter().position(|v| *v == s.theme).unwrap_or(0),
                    "theme",
                ),
            ),
            row(tr("Language"), "", Ctl::Drop(lang_choices()[lang_index(&s.lang)].1.into(), Hit::LangMenu)),
        ];
        y = self.rows_card(c, x, y, w, rows) - 12.0;
        c.text(&format!("Plume Passwords {}", plume_update::VERSION), rect(x, y, w, 20.0), Font::Small, t.t2, Align::Left);
        c.text(tr("Nothing is sent anywhere: the vault stays on this PC."), rect(x, y + 20.0, w, 20.0), Font::Small, t.t3, Align::Left);
        self.end_page(c, area, y + 64.0);
    }

    pub fn views_act(&mut self, hit: Hit, cx: &mut Cx) {
        match hit {
            Hit::Gen("new") => self.regenerate(),
            Hit::Gen("copy") => {
                let p = self.generated.clone();
                self.copy(&p, "generated", cx);
            }
            Hit::Gen(name) => {
                let g = &mut self.set.generator;
                match name {
                    "upper" => g.upper = !g.upper,
                    "lower" => g.lower = !g.lower,
                    "digits" => g.digits = !g.digits,
                    "symbols" => g.symbols = !g.symbols,
                    "lookalikes" => g.no_lookalikes = !g.no_lookalikes,
                    "capitalize" => g.capitalize = !g.capitalize,
                    "number" => g.number = !g.number,
                    _ => {}
                }
                self.set.save();
                self.regenerate();
            }
            Hit::Choice("genmode", i) => {
                self.set.generator.passphrase = i == 1;
                self.set.save();
                self.regenerate();
            }
            Hit::Choice("sep", i) => {
                self.set.generator.separator = SEPARATORS[i.min(3)].into();
                self.set.save();
                self.regenerate();
            }
            Hit::Choice("autolock", i) => {
                self.set.autolock_min = AUTOLOCK[i.min(AUTOLOCK.len() - 1)];
                self.settings_changed(cx);
            }
            Hit::Choice("clear", i) => {
                self.set.clear_clipboard_s = CLEAR[i.min(CLEAR.len() - 1)];
                self.settings_changed(cx);
            }
            Hit::Choice("hotkey", i) => {
                self.set.hotkey = i.min(HOTKEYS.len() - 1);
                self.settings_changed(cx);
            }
            Hit::Choice("theme", i) => {
                self.set.theme = ["system", "dark", "light"][i.min(2)].into();
                self.settings_changed(cx);
            }
            Hit::Choice("report", i) => {
                self.report_tab = Some(i);
                self.page_scroll = 0.0;
            }
            Hit::LangMenu => {
                self.menu_lang = !self.menu_lang;
                self.menu_hi = Some(lang_index(&self.set.lang));
            }
            Hit::Lang(i) => {
                self.menu_lang = false;
                let list = lang_choices();
                self.set.lang = list[i.min(list.len() - 1)].0.into();
                self.settings_changed(cx);
            }
            Hit::Toggle("winlock") => {
                self.set.lock_on_windows_lock = !self.set.lock_on_windows_lock;
                self.settings_changed(cx);
            }
            Hit::Toggle("autotype") => {
                self.set.autotype = !self.set.autotype;
                self.settings_changed(cx);
            }
            Hit::Toggle("enter") => {
                self.set.autotype_enter = !self.set.autotype_enter;
                self.settings_changed(cx);
            }
            Hit::Toggle("keep") => {
                self.set.keep_running = !self.set.keep_running;
                self.settings_changed(cx);
            }
            Hit::Toggle("autostart") => {
                let on = !self.autostart;
                if sys::set_autostart(on) {
                    self.autostart = on;
                }
            }
            Hit::Toggle("hello") => {
                let on = !self.hello_on;
                self.set_hello(on, cx);
            }
            Hit::Action("password") => self.open_modal(Modal::ChangePassword, cx),
            Hit::Action("import") => self.ask_file(Pick::Import, cx),
            Hit::Action("export") => self.ask_file(Pick::Export, cx),
            Hit::Action("csv") => self.open_modal(Modal::ExportCsv, cx),
            Hit::Action("restore") => self.ask_file(Pick::Restore, cx),
            Hit::Action("copies") => self.open_copies(cx),
            _ => {}
        }
        cx.repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plume_ui::lang::{ALL, Lang};

    #[test]
    fn every_language_is_offered() {
        let list = lang_choices();
        assert_eq!(list.len(), ALL.len() + 1);
        assert_eq!((list[0].0, lang_index("system")), ("system", 0));
        for (l, code, name) in ALL {
            assert_eq!(list[lang_index(code)], (code, name));
            // the code kept in the settings is the one `i18n::set` turns into that language
            assert_eq!(Lang::parse(list[lang_index(code)].0), Some(l));
        }
        for other in ["", "xx", "english", "auto"] {
            assert_eq!(lang_index(other), 0, "{other}");
        }
    }
}
