//! Startup and shortcuts: which Plume apps start with Windows (with the same switch as in each app), and the
//! keyboard shortcuts that work everywhere, read from each app's settings, with their conflicts. The table of what
//! each app does and the reading are in `autostart_core.rs`.

use super::{
    Page,
    autostart_core::{self as core, Conflict, Line},
    i18n::fill,
    rows::{self, GROUP},
    tr,
};
use crate::{
    apps::{self, ALL, App, COUNT},
    auto_update,
    card_menu::testing,
    startup,
    ui::{Hub, Id, SUITE_LOGO},
};
use plume_ui::{Align, Btn, Canvas, Color, Cx, Font, parts, rect};
use serde_json::{Value, json};
use std::any::Any;

/// The places of the page: a start-up switch (+ the app's place in `ALL`; Plume Suite's own is `SWITCH + COUNT`),
/// a shortcut's button (+ its line), the "Open" of a start-up the app manages alone (+ the app), the switch of a
/// start that opens the app's window (+ the app).
const SWITCH: u16 = 100;
/// "Install updates by itself" (auto_update.rs).
const AUTO: u16 = 1;
const KEYS: u16 = 200;
const OPEN: u16 = 300;
const WINDOW: u16 = 400;

/// An installed app that can start with Windows, and whether it does now. `window`: the start that opens its
/// window (every app with no start of its own, and Plume FEx's window), not one of its own.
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
    fn rescan(&mut self, hub: &mut Hub) {
        // Plume Suite's own start, as the Run key says (it may have been added or removed elsewhere)
        if hub.can_startup {
            hub.startup_on = startup::sync();
        }
        self.suite = hub.can_startup.then_some(hub.startup_on);
        let installed = hub.installed;
        let sender = hub.win.sender();
        std::thread::spawn(move || {
            let (rows, keys) = scan(&installed);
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
/// start, then the start that opens its window, for every app that has no start of its own (on or off: any
/// installed app can be made to start here).
fn scan(installed: &[bool; COUNT]) -> (Vec<Row>, Vec<Line>) {
    let mut rows = Vec::new();
    for app in apps::SHOWN.iter().map(|&i| ALL[i]).filter(|a| installed[*a as usize]) {
        if core::entry(app).start.is_some() {
            rows.push(Row { app, on: core::starts(app), window: false });
        }
        if core::opens_window(app) {
            rows.push(Row { app, on: core::starts_window(app), window: true });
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
        self.rescan(hub);
    }

    fn intro(&self) -> &'static str {
        tr("Choose which apps start when you sign in to Windows; what you turn off in Windows' settings shows as off here too.")
    }

    fn paint(&mut self, hub: &mut Hub, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let t = hub.theme.clone();
        self.suite = hub.can_startup.then_some(hub.startup_on);
        let top = y;
        let mut y = y;

        // Plume Suite, then the apps that wait or work out of sight: what each one does then
        let open = Btn::new(tr("Open"));
        let ow = c.btn_w(&open);
        let mut list: Vec<(Option<App>, String, &str, bool, u16)> = Vec::new();
        if let Some(on) = self.suite {
            let what = tr("Shows what is new after an update, and tells you when one is out.");
            list.push((None, "Plume Suite".into(), what, on, SWITCH + COUNT as u16));
            let what = tr(
                "When Windows starts and no Plume app is open. Each update is checked before it is installed. Turned off, Plume Suite only tells you about it.",
            );
            list.push((None, tr("Install updates by itself").into(), what, on && auto_update::on(), AUTO));
        }
        for r in self.rows.iter().filter(|r| !r.window) {
            let what = tr(core::entry(r.app).start_what);
            if core::switchable(r.app) {
                list.push((Some(r.app), r.app.name().into(), what, r.on, SWITCH + r.app as u16));
            } else {
                // (switched in the app itself: here, how it is, and the way there)
                let state = if r.on { tr("Turned on") } else { tr("Turned off") };
                list.push((Some(r.app), format!("{} · {state}", r.app.name()), what, r.on, OPEN + r.app as u16));
            }
        }
        if !list.is_empty() {
            y = c.group_title(x, y, w, tr("Starts with Windows"));
            let own = |n: u16| (OPEN..WINDOW).contains(&n);
            let rows: Vec<rows::Row> = list
                .iter()
                .map(|(app, name, what, _, n)| rows::Row {
                    label: name,
                    sub: what,
                    keep: if own(*n) { ow } else { 42.0 },
                    logo: Some(app.map_or(SUITE_LOGO, |a| a as usize)),
                    ..Default::default()
                })
                .collect();
            let (at, bottom) = rows::card(hub, c, x, y, w, &rows);
            for ((_, name, _, on, n), (r, whole)) in list.iter().zip(at) {
                if own(*n) {
                    hub.btn(c, r.centered(ow, 32.0), &open, Some(Id::Page(*n)));
                } else {
                    // the whole line switches
                    hub.page_hit(whole, *n);
                    hub.page_switch(c, r, name, *on, *n);
                }
            }
            y = bottom + GROUP;
        }

        // the others: their window opens, all the same way
        let windows: Vec<Row> = self.rows.iter().filter(|r| r.window).cloned().collect();
        if !windows.is_empty() {
            y = rows::group(hub, c, x, y, w, tr("Open a window at sign-in"), "");
            let rows: Vec<rows::Row> =
                windows.iter().map(|r| rows::Row { label: r.app.name(), keep: 42.0, logo: Some(r.app as usize), low: true, ..Default::default() }).collect();
            let (at, bottom) = rows::card(hub, c, x, y, w, &rows);
            for (r, (at, whole)) in windows.iter().zip(at) {
                let n = WINDOW + r.app as u16;
                hub.page_hit(whole, n);
                hub.page_switch(c, at, r.app.name(), r.on, n);
            }
            y = bottom + GROUP;
        }

        // the keyboard shortcuts that work everywhere: what they do, the keys, and where to change them
        if !self.keys.is_empty() {
            let words = tr("They work even when the app's window is not in front. Each app keeps its own: change them in the app.");
            y = rows::group(hub, c, x, y, w, tr("Keyboard shortcuts that work everywhere"), words);
            let keys = self.keys.clone();
            let texts: Vec<(String, String, Option<Color>, String, f32, f32)> = keys
                .iter()
                .map(|l| {
                    let what = fill(tr("{app}: {what}"), &[("app", l.app.name()), ("what", tr(l.what))]);
                    let st = status(l, hub);
                    let bg = if t.dark { Color::hex(0x242426) } else { Color::hex(0xffffff) };
                    let loud = matches!(l.conflict, Conflict::Plume(_) | Conflict::Windows);
                    let ink = st.as_ref().filter(|_| loud).map(|s| parts::readable(s.1, bg));
                    let sub = st.map_or(String::new(), |(word, _, text)| format!("{word} · {text}"));
                    let chip = l.keys.as_ref().map_or(l.raw.clone(), |k| k.label());
                    let kw = c.text_width(&chip, Font::BodyBold).ceil() + 20.0;
                    (what, sub, ink, chip, kw, c.btn_w(&Btn::new(button_label(l))))
                })
                .collect();
            let widest = texts.iter().map(|x| x.5).fold(0.0, f32::max);
            let rows: Vec<rows::Row> = keys
                .iter()
                .zip(&texts)
                .map(|(l, (what, sub, ink, _, kw, _))| rows::Row {
                    label: what,
                    sub,
                    ink: *ink,
                    keep: kw + 10.0 + widest,
                    logo: Some(l.app as usize),
                    ..Default::default()
                })
                .collect();
            let (at, bottom) = rows::card(hub, c, x, y, w, &rows);
            for (k, (l, (_, _, ink, chip, kw, _))) in keys.iter().zip(&texts).enumerate() {
                let r = at[k].0;
                let r = r.centered(r.w, 32.0);
                // the keys in a small frame (its edge in the colour of a conflict); none: no frame
                if !chip.is_empty() {
                    let key = rect(r.x, r.y + 2.0, *kw, 28.0);
                    c.fill_round(key, 8.0, t.fill);
                    c.stroke_round(key, 8.0, ink.unwrap_or(t.ring), 1.0);
                    c.text(chip, key, Font::BodyBold, if l.on { t.t1 } else { t.t3 }, Align::Center);
                }
                let b = Btn::new(button_label(l)).named(rows[k].label);
                hub.btn(c, rect(r.x + kw + 10.0, r.y, widest, 32.0), &b, Some(Id::Page(KEYS + k as u16)));
            }
            y = bottom + GROUP;
        }

        // nothing at all
        if self.loaded && self.rows.is_empty() && self.keys.is_empty() {
            let text = tr(
                "None of the apps you have installed starts with Windows or has a shortcut that works everywhere. Launcher, Clipboard, Passwords, Notepad and a few others do.",
            );
            y = c.empty(rect(x, y, w, 300.0), &crate::frame::ic::START, tr("Nothing starts by itself"), text) + GROUP;
        }
        (y - top - GROUP).max(0.0)
    }

    fn act(&mut self, n: u16, hub: &mut Hub, cx: &mut Cx) {
        match n {
            AUTO if hub.can_startup => {
                let on = !(hub.startup_on && auto_update::on());
                super::set_setting(auto_update::SETTING, on.into());
                // (it happens when Plume Suite starts with Windows)
                if on && !hub.startup_on {
                    hub.startup_on = true;
                    startup::set(true);
                    self.suite = Some(true);
                }
            }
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
                self.rescan(hub);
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
                self.rescan(hub);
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
            "auto_update": self.suite.map(|on| on && auto_update::on()),
            "auto_n": AUTO,
            "suite_n": SWITCH + COUNT as u16,
            "starts": self.rows.iter().filter(|r| !r.window).map(|r| json!({
                "app": r.app.key(), "on": r.on, "switchable": core::switchable(r.app),
                "n": if core::switchable(r.app) { SWITCH + r.app as u16 } else { OPEN + r.app as u16 },
            })).collect::<Vec<_>>(),
            // the starts that open an app's window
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
