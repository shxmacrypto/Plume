//! Startup and shortcuts: which Plume apps start with Windows (with the same switch as in each app), and the
//! keyboard shortcuts that work everywhere, read from each app's settings, with their conflicts. The table of what
//! each app does and the reading are in `autostart_core.rs`.

use super::{
    Page,
    autostart_core::{self as core, Conflict, Line},
    i18n::fill,
    tr,
};
use crate::{
    apps::{self, ALL, App, COUNT},
    card_menu::testing,
    startup,
    ui::{Hub, SUITE_LOGO},
};
use plume_ui::{Align, Canvas, Color, Cx, Font, rect};
use serde_json::{Value, json};
use std::any::Any;

/// The places of the page: a start-up switch (+ the app's place in `ALL`; Plume Suite's own is `SWITCH + COUNT`),
/// a shortcut's button (+ its line), the "Open" of a start-up the app manages alone (+ the app), the switch of a
/// start that opens the app's window (+ the app).
const SWITCH: u16 = 100;
const KEYS: u16 = 200;
const OPEN: u16 = 300;
const WINDOW: u16 = 400;

/// An installed app that can start with Windows, and whether it does now. `window`: the start that opens its
/// window (added from Plume Task), not one of its own.
#[derive(Clone, Debug)]
struct Row {
    app: App,
    on: bool,
    window: bool,
}

#[derive(Default)]
pub struct Autostart {
    /// The first reading is back.
    loaded: bool,
    rows: Vec<Row>,
    keys: Vec<Line>,
    /// Plume Suite's own switch (None: a development build, nothing to switch), as last seen.
    suite: Option<bool>,
    /// The apps the page opened (tests: only noted), "<app key> <argument>".
    launched: Vec<String>,
}

impl Autostart {
    pub fn new() -> Autostart {
        Autostart::default()
    }

    /// Reads again what starts with Windows and the shortcuts (registry and settings files: on a thread).
    /// `keep`: the starts that open a window stay listed even once switched off (until the page is shown again).
    fn rescan(&mut self, hub: &mut Hub, keep: bool) {
        // Plume Suite's own start, as the Run key says (it may have been added or removed in Plume Task)
        if hub.can_startup {
            hub.startup_on = startup::sync();
        }
        self.suite = hub.can_startup.then_some(hub.startup_on);
        let installed = hub.installed;
        let kept: Vec<App> = if keep { self.rows.iter().filter(|r| r.window).map(|r| r.app).collect() } else { Vec::new() };
        let sender = hub.win.sender();
        std::thread::spawn(move || {
            let (rows, keys) = scan(&installed, &kept);
            super::later::<Autostart>(&sender, super::AUTOSTART, move |page, _, _| {
                page.rows = rows;
                page.keys = keys;
                page.loaded = true;
            });
        });
    }

    /// Opens the app (on the setting of its shortcut when it has an argument for it).
    fn launch(&mut self, app: App, arg: Option<&str>, hub: &mut Hub, cx: &mut Cx) {
        self.launched.push(format!("{} {}", app.key(), arg.unwrap_or("")).trim().to_string());
        if testing() {
            return;
        }
        let ok = std::process::Command::new(app.exe()).args(arg).current_dir(apps::install_dir()).spawn().is_ok();
        if !ok {
            hub.say(fill(tr("Couldn't open {app}."), &[("app", app.name())]), cx);
        }
    }
}

/// What starts with Windows and the shortcuts of the installed apps (in the order of the cards): each app's own
/// start, then the start that opens its window when there is one (or when `kept`).
fn scan(installed: &[bool; COUNT], kept: &[App]) -> (Vec<Row>, Vec<Line>) {
    let mut rows = Vec::new();
    for app in apps::SHOWN.iter().map(|&i| ALL[i]).filter(|a| installed[*a as usize]) {
        if core::entry(app).start.is_some() {
            rows.push(Row { app, on: core::starts(app), window: false });
        }
        let on = core::starts_window(app);
        if on || (kept.contains(&app) && core::opens_window(app)) {
            rows.push(Row { app, on, window: true });
        }
    }
    (rows, core::shortcuts(installed, &core::run_has))
}

/// The word and colour of a shortcut's state, and what it means (None: nothing to say).
fn status(l: &Line, hub: &Hub) -> Option<(&'static str, Color, String)> {
    let t = &hub.theme;
    let names = |v: &[App]| v.iter().map(|a| a.name()).collect::<Vec<_>>().join(", ");
    Some(match &l.conflict {
        Conflict::Plume(others) => {
            (tr("Conflict"), t.red, fill(tr("{apps} uses the same keys. Only the first app opened gets them."), &[("apps", &names(others))]))
        }
        Conflict::Windows => (tr("Taken by Windows"), t.orange, tr("Windows keeps these keys for itself, so the app does not get them.").to_string()),
        Conflict::Replaces => (tr("Replaces Windows"), t.accent, tr("Used instead of Windows' own shortcut, on purpose.").to_string()),
        Conflict::None if !l.on => (tr("Turned off"), t.t3, fill(tr("Not in use: turned off in {app}."), &[("app", l.app.name())])),
        Conflict::None if !l.changeable => (tr("Fixed keys"), t.t3, tr("This shortcut can't be changed.").to_string()),
        Conflict::None => return None,
    })
}

impl Page for Autostart {
    fn shown(&mut self, hub: &mut Hub, _cx: &mut Cx) {
        self.rescan(hub, false);
    }

    fn paint(&mut self, hub: &mut Hub, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let t = hub.theme.clone();
        self.suite = hub.can_startup.then_some(hub.startup_on);
        let top = y;
        let mut y = y;
        let inner = w - 40.0;
        // narrow: the buttons go under the texts rather than beside them
        let narrow = w < 520.0;
        let text_x = x + 20.0 + 32.0 + 14.0;

        // ── what starts with Windows
        if self.suite.is_some() || !self.rows.is_empty() {
            let intro = tr("These apps start by themselves when you sign in to Windows. Each switch does the same as the one in the app.");
            let intro_h = c.text_height(intro, inner, Font::Small);
            // (Plume Suite first, then each app: logo, name, what it does, switch or button, and the number of
            // its switch or button)
            let mut lines: Vec<(Option<App>, String, &str, bool, u16)> = Vec::new();
            if let Some(on) = self.suite {
                lines.push((None, "Plume Suite".into(), tr("Shows what is new after an update, and tells you when one is out."), on, SWITCH + COUNT as u16));
            }
            for r in &self.rows {
                let (what, n) = if r.window {
                    (tr("Opens its window when you sign in."), WINDOW + r.app as u16)
                } else if core::switchable(r.app) {
                    (tr(core::entry(r.app).start_what), SWITCH + r.app as u16)
                } else {
                    (tr(core::entry(r.app).start_what), OPEN + r.app as u16)
                };
                lines.push((Some(r.app), r.app.name().into(), what, r.on, n));
            }
            let right_w = |c: &mut Canvas, n: u16| if (OPEN..WINDOW).contains(&n) { c.text_width(tr("Open"), Font::BodyBold) + 40.0 } else { 36.0 };
            let mut heights = Vec::new();
            for (_, _, what, _, n) in &lines {
                let rw = right_w(c, *n);
                let tw = if narrow && rw > 36.0 { w - 20.0 - (text_x - x) } else { w - 20.0 - (text_x - x) - rw - 16.0 };
                let h = 22.0 + c.text_height(what, tw.max(60.0), Font::Small) + if narrow && rw > 36.0 { 42.0 } else { 0.0 };
                heights.push((h.max(32.0), tw.max(60.0), rw));
            }
            let card_h = 20.0 + 26.0 + 6.0 + intro_h + 14.0 + heights.iter().map(|h| h.0 + 16.0).sum::<f32>() + 4.0;
            hub.card(c, rect(x, y, w, card_h));
            c.text(tr("Starts with Windows"), rect(x + 20.0, y + 20.0, inner, 26.0), Font::Large, t.t1, Align::Left);
            c.text_block(intro, rect(x + 20.0, y + 52.0, inner, intro_h), Font::Small, t.t2);
            let mut ry = y + 52.0 + intro_h + 14.0;
            for (k, (app, name, what, on, n)) in lines.iter().enumerate() {
                let (h, tw, rw) = heights[k];
                if k > 0 {
                    c.hline(x + 20.0, ry - 8.0, inner, t.sep);
                }
                hub.logo(c, app.map_or(SUITE_LOGO, |a| a as usize), rect(x + 20.0, ry, 32.0, 32.0));
                let own = (OPEN..WINDOW).contains(n);
                let shown = if own { format!("{name} · {}", if *on { tr("Turned on") } else { tr("Turned off") }) } else { name.clone() };
                c.text(&shown, rect(text_x, ry, tw, 20.0), Font::BodyBold, t.t1, Align::Left);
                c.text_block(what, rect(text_x, ry + 22.0, tw, h - 22.0), Font::Small, t.t2);
                match *n {
                    n if own => {
                        let b = if narrow { rect(text_x, ry + h - 34.0, rw, 32.0) } else { rect(x + w - 20.0 - rw, ry, rw, 32.0) };
                        hub.page_button(c, b, tr("Open"), false, Some(n));
                    }
                    n => {
                        hub.toggle(c, x + w - 20.0 - 36.0, ry + 4.0, "", *on, n);
                        // the whole line switches
                        hub.page_hit(rect(x + 10.0, ry - 6.0, w - 20.0, h + 12.0), n);
                    }
                }
                ry += h + 16.0;
            }
            y += card_h + 14.0;
        }

        // ── the keyboard shortcuts that work everywhere
        if !self.keys.is_empty() {
            let intro = tr("They work even when the app's window is not in front. Each app keeps its own: change them in the app.");
            let intro_h = c.text_height(intro, inner, Font::Small);
            let mut heights = Vec::new();
            for l in &self.keys {
                let label = button_label(l);
                let bw = c.text_width(label, Font::BodyBold) + 40.0;
                let tw = if narrow { w - 20.0 - (text_x - x) } else { w - 20.0 - (text_x - x) - bw - 16.0 }.max(60.0);
                let what = fill(tr("{app}: {what}"), &[("app", l.app.name()), ("what", tr(l.what))]);
                let what_h = c.text_height(&what, tw, Font::Small);
                // the word, then its explanation after it or under it (as painted below)
                let st_h = status(l, hub).map_or(0.0, |(word, _, s)| {
                    let after = tw - (c.text_width(word, Font::SmallBold) + 18.0) - 8.0;
                    6.0 + if c.text_width(&s, Font::Small) <= after { 22.0 } else { 24.0 + c.text_height(&s, tw, Font::Small) }
                });
                let h = 28.0 + 4.0 + what_h + st_h + if narrow { 42.0 } else { 0.0 };
                heights.push((h.max(32.0), tw, bw, what, what_h));
            }
            let card_h = 20.0 + 26.0 + 6.0 + intro_h + 14.0 + heights.iter().map(|h| h.0 + 16.0).sum::<f32>() + 4.0;
            hub.card(c, rect(x, y, w, card_h));
            c.text(tr("Keyboard shortcuts that work everywhere"), rect(x + 20.0, y + 20.0, inner, 26.0), Font::Large, t.t1, Align::Left);
            c.text_block(intro, rect(x + 20.0, y + 52.0, inner, intro_h), Font::Small, t.t2);
            let mut ry = y + 52.0 + intro_h + 14.0;
            let keys = self.keys.clone();
            for (k, l) in keys.iter().enumerate() {
                let (h, tw, bw, what, what_h) = &heights[k];
                if k > 0 {
                    c.hline(x + 20.0, ry - 8.0, inner, t.sep);
                }
                hub.logo(c, l.app as usize, rect(x + 20.0, ry, 32.0, 32.0));
                let st = status(l, hub);
                // the keys, in a chip (its edge in the colour of a conflict)
                let keys_text = l.keys.as_ref().map_or(l.raw.clone(), |k| k.label());
                let kw = (c.text_width(&keys_text, Font::BodyBold) + 24.0).min(*tw);
                let chip = rect(text_x, ry, kw, 28.0);
                c.fill_round(chip, 8.0, t.fill);
                if let Some((_, ink, _)) = st.as_ref().filter(|_| matches!(l.conflict, Conflict::Plume(_) | Conflict::Windows)) {
                    c.stroke_round(chip, 8.0, *ink, 1.5);
                }
                c.text(&keys_text, chip, Font::BodyBold, if l.on { t.t1 } else { t.t3 }, Align::Center);
                c.text_block(what, rect(text_x, ry + 32.0, *tw, *what_h), Font::Small, t.t2);
                if let Some((word, ink, text)) = &st {
                    let sy = ry + 32.0 + what_h + 6.0;
                    let pw = c.text_width(word, Font::SmallBold) + 18.0;
                    let pill = rect(text_x, sy + 1.0, pw, 20.0);
                    c.fill_round(pill, 10.0, ink.fade(0.16));
                    c.text(word, pill, Font::SmallBold, *ink, Align::Center);
                    // the explanation after the word, or under it when the line is short
                    let after = tw - pw - 8.0;
                    if c.text_width(text, Font::Small) <= after {
                        c.text(text, rect(text_x + pw + 8.0, sy, after, 22.0), Font::Small, t.t2, Align::Left);
                    } else {
                        let th = c.text_height(text, *tw, Font::Small);
                        c.text_block(text, rect(text_x, sy + 24.0, *tw, th), Font::Small, t.t2);
                    }
                }
                let b = if narrow { rect(text_x, ry + h - 34.0, *bw, 32.0) } else { rect(x + w - 20.0 - bw, ry, *bw, 32.0) };
                hub.page_button(c, b, button_label(l), false, Some(KEYS + k as u16));
                ry += h + 16.0;
            }
            y += card_h + 14.0;
        }

        // ── nothing at all
        if self.loaded && self.rows.is_empty() && self.keys.is_empty() {
            let text = tr(
                "None of the apps you have installed starts with Windows or has a shortcut that works everywhere. Launcher, Clipboard, Passwords, Notepad and a few others do.",
            );
            let th = c.text_height(text, inner, Font::Small);
            let card_h = 20.0 + 26.0 + 6.0 + th + 20.0;
            hub.card(c, rect(x, y, w, card_h));
            c.text(tr("Nothing starts by itself"), rect(x + 20.0, y + 20.0, inner, 26.0), Font::Large, t.t1, Align::Left);
            c.text_block(text, rect(x + 20.0, y + 52.0, inner, th), Font::Small, t.t2);
            y += card_h + 14.0;
        }
        (y - top - 14.0).max(0.0)
    }

    fn act(&mut self, n: u16, hub: &mut Hub, cx: &mut Cx) {
        match n {
            _ if n == SWITCH + COUNT as u16 => {
                if !hub.can_startup {
                    return;
                }
                hub.startup_on = !hub.startup_on;
                startup::set(hub.startup_on);
                self.suite = Some(hub.startup_on);
                let name = &[("app", "Plume Suite")];
                hub.say(fill(if hub.startup_on { tr("{app} now starts with Windows.") } else { tr("{app} no longer starts with Windows.") }, name), cx);
            }
            SWITCH..KEYS => {
                let i = (n - SWITCH) as usize;
                let Some(row) = self.rows.iter_mut().find(|r| r.app as usize == i && !r.window) else { return };
                let (app, on) = (row.app, !row.on);
                if core::set_start(app, on) {
                    row.on = on;
                    let name = &[("app", app.name())];
                    hub.say(fill(if on { tr("{app} now starts with Windows.") } else { tr("{app} no longer starts with Windows.") }, name), cx);
                } else {
                    hub.say(tr("Couldn't change it.").to_string(), cx);
                }
                self.rescan(hub, true);
            }
            WINDOW.. => {
                let i = (n - WINDOW) as usize;
                let Some(row) = self.rows.iter_mut().find(|r| r.app as usize == i && r.window) else { return };
                let (app, on) = (row.app, !row.on);
                if core::set_window(app, on) {
                    row.on = on;
                    let name = &[("app", app.name())];
                    hub.say(fill(if on { tr("{app} now starts with Windows.") } else { tr("{app} no longer starts with Windows.") }, name), cx);
                } else {
                    hub.say(tr("Couldn't change it.").to_string(), cx);
                }
                self.rescan(hub, true);
            }
            KEYS..OPEN => {
                let Some(l) = self.keys.get((n - KEYS) as usize).cloned() else { return };
                let arg = core::entry(l.app).settings_arg.filter(|_| l.changeable);
                self.launch(l.app, arg, hub, cx);
            }
            _ => {
                if let Some(&app) = ALL.get(n.saturating_sub(OPEN) as usize) {
                    self.launch(app, None, hub, cx);
                }
            }
        }
        cx.repaint();
    }

    fn state(&self) -> Value {
        let conflict = |c: &Conflict| match c {
            Conflict::None => json!(null),
            Conflict::Plume(v) => json!({ "kind": "plume", "with": v.iter().map(|a| a.key()).collect::<Vec<_>>() }),
            Conflict::Windows => json!({ "kind": "windows" }),
            Conflict::Replaces => json!({ "kind": "replaces" }),
        };
        json!({
            "loaded": self.loaded,
            "suite": self.suite,
            "suite_n": SWITCH + COUNT as u16,
            "starts": self.rows.iter().filter(|r| !r.window).map(|r| json!({
                "app": r.app.key(), "on": r.on, "switchable": core::switchable(r.app),
                "n": if core::switchable(r.app) { SWITCH + r.app as u16 } else { OPEN + r.app as u16 },
            })).collect::<Vec<_>>(),
            // the starts that open an app's window (added in Plume Task)
            "windows": self.rows.iter().filter(|r| r.window).map(|r| json!({ "app": r.app.key(), "on": r.on, "n": WINDOW + r.app as u16 })).collect::<Vec<_>>(),
            "shortcuts": self.keys.iter().enumerate().map(|(k, l)| json!({
                "app": l.app.key(), "what": l.what, "keys": l.keys.as_ref().map(|k| k.label()), "raw": l.raw,
                "on": l.on, "changeable": l.changeable, "conflict": conflict(&l.conflict), "n": KEYS + k as u16,
            })).collect::<Vec<_>>(),
            "empty": self.loaded && self.rows.is_empty() && self.keys.is_empty(),
            "launched": self.launched,
        })
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

/// "Change" when the app opens on the shortcut's setting, otherwise "Open".
fn button_label(l: &Line) -> &'static str {
    if l.changeable && core::entry(l.app).settings_arg.is_some() { tr("Change keys") } else { tr("Open") }
}
