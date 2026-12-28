//! Settings > Phone: the switch of the phone link (crate::link), its QR code, the question "Link this phone?", the
//! linked phones with Remove, and a status line. The link itself runs on its own threads and tells this window.

use super::{
    App, Hit, View,
    settings_view::{Ctl, SetBtn, SetRow},
    with_app,
};
use crate::{
    i18n::{fill, filled, tr},
    link::{self, Note, Status},
    yt,
};
use plume_ui::{Align, Btn, Canvas, Color, Cx, Font, Rect, parts::BTN_H, rect};
use std::{
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct PhoneUi {
    pub svc: Option<link::Service>,
    started: bool,
    /// Scroll the settings to the Phone group at the next image (a phone asks to be linked).
    reveal: bool,
    /// The QR code's address and its modules (made once per code).
    qr: Option<(String, Vec<bool>, usize)>,
    /// "Keep serving my phone when I close Plume Music" (link.json).
    pub keep: bool,
    /// Minutes before Windows sleeps on its own (None: never), and when it was read.
    sleep: Option<(Option<u32>, Instant)>,
}

/// YYYY-MM-DD of a moment (seconds since 1970), in the PC's time zone.
fn day(secs: u64) -> String {
    use windows::Win32::{
        Foundation::{FILETIME, SYSTEMTIME},
        System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
    };
    let t = secs.saturating_add(11_644_473_600).saturating_mul(10_000_000);
    let ft = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
    let (mut utc, mut loc) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        let _ = FileTimeToSystemTime(&ft, &mut utc);
        if SystemTimeToTzSpecificLocalTime(None, &utc, &mut loc).is_err() {
            loc = utc;
        }
    }
    format!("{:04}-{:02}-{:02}", loc.wYear, loc.wMonth, loc.wDay)
}

fn qr_modules(text: &str) -> Option<(Vec<bool>, usize)> {
    let code = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::M).ok()?;
    let n = code.width();
    Some((code.to_colors().into_iter().map(|c| c == qrcode::Color::Dark).collect(), n))
}

impl App {
    /// At the first tick: the link starts when its switch was left on.
    pub(super) fn phone_tick(&mut self) {
        if !self.phone.started {
            self.phone.started = true;
            self.phone.keep = link::keeps();
            if link::is_on() {
                self.phone_start();
            }
        }
        super::phone_tray::KEEP.store(self.phone.svc.is_some() && self.phone.keep, std::sync::atomic::Ordering::SeqCst);
    }

    /// Windows' own sleep, read now and then (never changed here).
    fn phone_sleep(&mut self) -> Option<u32> {
        if self.phone.sleep.is_none_or(|(_, at)| at.elapsed() > Duration::from_secs(30)) {
            self.phone.sleep = Some((super::phone_tray::sleep_minutes(), Instant::now()));
        }
        self.phone.sleep.and_then(|s| s.0)
    }

    fn phone_start(&mut self) {
        let ask = Mutex::new(self.win.sender());
        let source = link::AppSource {
            snapshot: Box::new(move || {
                let (tx, rx) = mpsc::channel();
                let sent = ask.lock().unwrap_or_else(|e| e.into_inner()).send(move |h, _| {
                    if let Some(app) = with_app(h) {
                        let _ = tx.send(app.phone_snapshot());
                    }
                });
                if !sent {
                    return None;
                }
                rx.recv_timeout(Duration::from_secs(3)).ok()
            }),
        };
        let tell = Mutex::new(self.win.sender());
        self.phone.svc = Some(link::start(Arc::new(source), move |n| {
            tell.lock().unwrap_or_else(|e| e.into_inner()).send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.phone_note(n, cx);
                }
            });
        }));
    }

    /// What the phone may see of the library (link::serve makes ids of it: never a path).
    fn phone_snapshot(&self) -> link::serve::Snapshot {
        link::serve::Snapshot {
            songs: self.lib.songs().into_iter().cloned().collect(),
            lists: self.lib.playlists.iter().map(|p| (p.id.clone(), p.name.clone(), p.tracks.clone())).collect(),
            liked: self.lib.liked(),
        }
    }

    fn phone_note(&mut self, n: Note, cx: &mut Cx) {
        match n {
            Note::Changed => {}
            Note::Ask(_) => {
                // the question is in Settings > Phone: shown, and the window comes forward (never in tests)
                if self.view != View::Settings {
                    self.go(View::Settings, cx);
                }
                self.phone.reveal = true;
                if std::env::var_os("PLUME_MUSIC_TEST_PORT").is_none() {
                    self.win.bring_to_front();
                }
                self.say(tr("A phone asks to be linked"), cx);
            }
            Note::Linked(name) => self.say(fill(tr("Phone linked: {name}"), &[&name]), cx),
            Note::Connected(name) => self.say(fill(tr("Phone connected: {name}"), &[&name]), cx),
        }
        cx.repaint();
    }

    fn phone_status(&self) -> String {
        let Some(svc) = &self.phone.svc else { return String::new() };
        let v = svc.view();
        if v.ask.is_some() {
            return tr("A phone asks to be linked").into();
        }
        match v.status {
            Status::Connected(name) => {
                let via = if v.via_relay == Some(true) { tr("Through the relay") } else { tr("Direct") };
                format!("{}  ·  {via}", fill(tr("Connected: {name}"), &[&name]))
            }
            Status::Starting => tr("Starting…").into(),
            Status::Offline => tr("Cannot reach the relay. Trying again…").into(),
            Status::NoRelay => tr("The relay does not offer this yet.").into(),
            Status::Waiting if v.last_end.as_deref() == Some("nodirect") => {
                tr("Your phone and this PC could not reach each other directly. Try with both on the same Wi-Fi.").into()
            }
            Status::Waiting if v.last_end.as_deref() == Some("cap") => {
                tr("The relay's daily limit for your phone is reached. A direct connection still works.").into()
            }
            Status::Waiting => tr("Waiting for your phone").into(),
        }
    }

    /// The Phone group of the settings; returns the y under it.
    pub(super) fn paint_phone(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let p = self.pal.clone();
        if self.phone.reveal {
            // (y is on screen: the page's own top is y + scroll)
            self.phone.reveal = false;
            self.scroll_to = (self.scroll + y - super::TOP_H - 40.0).max(0.0);
        }
        let mut y = self.group(c, x, y, w, tr("Phone"));
        let on = self.phone.svc.is_some();
        let mut rows = vec![SetRow::new(
            tr("Your music on your phone"),
            tr("Off by default. Works while Plume Music is open on this PC."),
            Ctl::Toggle(Hit::Toggle("phone"), on),
        )];
        if on {
            // (said in full, on as many lines as it needs)
            let mut note = tr("Plume Music then waits near the clock, silent. The PC must be on, not asleep, with Plume Music started.").to_string();
            if let Some(m) = self.phone_sleep() {
                note.push(' ');
                note.push_str(&fill(tr("This PC goes to sleep after {n} minutes: your phone cannot reach it then."), &[&m.to_string()]));
            }
            rows.push(SetRow::new(tr("Keep serving my phone when I close Plume Music"), note, Ctl::Toggle(Hit::Toggle("phone_keep"), self.phone.keep)));
        }
        let status = self.phone_status();
        let view = self.phone.svc.as_ref().map(|s| s.view());
        let mut qr = None;
        if let Some(v) = &view {
            rows.push(SetRow::new(tr("Status"), status, Ctl::None));
            if let Some(name) = &v.ask {
                rows.push(SetRow::new(
                    fill(tr("Link this phone? {name}"), &[name]),
                    tr("Only if it is your phone, the one that just scanned the code."),
                    Ctl::Buttons(vec![
                        SetBtn::new(tr("No"), Hit::Action("phone_no")),
                        SetBtn { primary: true, ..SetBtn::new(tr("Link"), Hit::Action("phone_yes")) },
                    ]),
                ));
            } else if v.qr.is_some() {
                qr = v.qr.clone();
            } else {
                rows.push(SetRow::new(
                    tr("Link a phone"),
                    tr("Shows a code to scan with your phone's camera."),
                    Ctl::Buttons(vec![SetBtn { primary: true, ..SetBtn::new(tr("Link a phone"), Hit::Action("phone_qr")) }]),
                ));
            }
        }
        y = self.set_card(c, x, y, w, rows);
        if let Some((url, until)) = qr {
            if self.phone.qr.as_ref().is_none_or(|q| q.0 != url)
                && let Some((m, n)) = qr_modules(&url)
            {
                self.phone.qr = Some((url, m, n));
            }
            let left = until.saturating_duration_since(Instant::now()).as_secs();
            let card = rect(x, y + 12.0, w, 256.0);
            self.panel_card(c, card);
            self.paint_phone_qr(c, rect(card.x + 18.0, card.y + 18.0, 220.0, 220.0));
            let (tx, tw) = (card.x + 262.0, w - 280.0);
            let cap = tr("Scan this code with your phone's camera. It works once, within 5 minutes.");
            let ch = c.text_height(cap, tw, Font::Body);
            let ty = card.y + 26.0;
            c.text_block(cap, rect(tx, ty, tw, ch), Font::Body, p.t1);
            let time = filled("Time left: {m}:{s}", &[&(left / 60).to_string(), &format!("{:02}", left % 60)]);
            c.text(&time, rect(tx, ty + ch + 8.0, tw, 22.0), Font::Small, p.t3, Align::Left);
            let cw = c.btn_w(&Btn::new(tr("Close")));
            self.pill(c, rect(tx, ty + ch + 44.0, cw, BTN_H), tr("Close"), false, Hit::Action("phone_qr_close"));
            y = card.bottom();
        }
        let phones = view.map(|v| v.phones).unwrap_or_default();
        if !phones.is_empty() {
            let rows = phones
                .iter()
                .enumerate()
                .map(|(i, (_, name, added))| {
                    let when = fill(tr("Linked: {date}"), &[&day(*added)]);
                    SetRow::new(name.clone(), when, Ctl::Buttons(vec![SetBtn::new(tr("Remove"), Hit::Choice("phone_remove", i))]))
                })
                .collect();
            y = self.set_card(c, x, y + 12.0, w, rows);
        }
        if on && !yt::have_ffmpeg() {
            y = self.phone_note_line(c, x, y, w, tr("FFmpeg is not installed: songs your phone cannot play as they are will not be sent."));
        }
        y = self.phone_note_line(
            c,
            x,
            y,
            w,
            tr("Your phone asks, and this PC sends it the song straight, encrypted; a song received once plays on the phone even with the PC off and the screen locked."),
        );
        self.phone_note_line(c, x, y, w, tr("The phone can only list and fetch your songs: it cannot change anything on this PC."))
    }

    /// A small grey sentence, on as many lines as it needs.
    fn phone_note_line(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, s: &str) -> f32 {
        let h = c.text_height(s, w, Font::Small);
        c.text_block(s, rect(x, y + 8.0, w, h), Font::Small, self.pal.t3);
        y + h + 10.0
    }

    /// The QR code, black on white with its quiet zone (cameras need it), whole device pixels per module.
    fn paint_phone_qr(&mut self, c: &mut Canvas, r: Rect) {
        c.fill_round(r, 14.0, Color::hex(0xffffff));
        let Some((_, m, n)) = &self.phone.qr else { return };
        let n = *n;
        let k = c.scale();
        let cell = (((r.w - 24.0) * k / n as f32).floor().max(1.0)) / k;
        let size = cell * n as f32;
        let (ox, oy) = (c.snap(r.x + (r.w - size) / 2.0), c.snap(r.y + (r.h - size) / 2.0));
        let ink = Color::hex(0x101014);
        for yy in 0..n {
            let mut xx = 0;
            while xx < n {
                if m.get(yy * n + xx).copied().unwrap_or(false) {
                    let start = xx;
                    while xx < n && m.get(yy * n + xx).copied().unwrap_or(false) {
                        xx += 1;
                    }
                    c.fill(rect(ox + start as f32 * cell, oy + yy as f32 * cell, (xx - start) as f32 * cell, cell), ink);
                } else {
                    xx += 1;
                }
            }
        }
    }

    /// The clicks of the Phone group (false: not one of them).
    pub(super) fn phone_act(&mut self, hit: &Hit, cx: &mut Cx) -> bool {
        match hit {
            Hit::Toggle("phone_keep") => {
                self.phone.keep = !self.phone.keep;
                link::set_keep(self.phone.keep);
                self.phone_tick();
            }
            Hit::Toggle("phone") => {
                if self.phone.svc.take().is_some() {
                    link::set_on(false);
                } else {
                    link::set_on(true);
                    self.phone_start();
                }
                self.phone_tick();
            }
            Hit::Action("phone_qr") => {
                if let Some(s) = &self.phone.svc {
                    s.pair();
                }
            }
            Hit::Action("phone_qr_close") => {
                if let Some(s) = &self.phone.svc {
                    s.close_pair();
                }
            }
            Hit::Action(a @ ("phone_yes" | "phone_no")) => {
                if let Some(s) = &self.phone.svc {
                    s.answer(*a == "phone_yes");
                }
            }
            Hit::Choice("phone_remove", i) => {
                if let Some(s) = &self.phone.svc
                    && let Some((id, _, _)) = s.view().phones.get(*i)
                {
                    s.remove(id);
                }
            }
            _ => return false,
        }
        cx.repaint();
        true
    }
}

/// The test hook's `phone` command: {"cmd":"phone","do":"on"|"off"|"pair"|"close"|"yes"|"no"|"remove","i":0}. Its
/// answer: the switch, the status, the QR code's address, the question, the phones (never their keys).
#[cfg(feature = "test-hook")]
pub fn hook(app: &mut App, cmd: &serde_json::Value, cx: &mut Cx) -> serde_json::Value {
    let hit = match cmd["do"].as_str().unwrap_or("") {
        "on" if app.phone.svc.is_none() => Some(Hit::Toggle("phone")),
        "off" if app.phone.svc.is_some() => Some(Hit::Toggle("phone")),
        "pair" => Some(Hit::Action("phone_qr")),
        "close" => Some(Hit::Action("phone_qr_close")),
        "yes" => Some(Hit::Action("phone_yes")),
        "no" => Some(Hit::Action("phone_no")),
        "remove" => Some(Hit::Choice("phone_remove", cmd["i"].as_u64().unwrap_or(0) as usize)),
        "keep" if cmd["on"].as_bool() != Some(app.phone.keep) => Some(Hit::Toggle("phone_keep")),
        // the window's close button, and the icon's menu (the same handler as a real click on it)
        "close_window" => {
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                    Some(app.win.hwnd),
                    windows::Win32::UI::WindowsAndMessaging::WM_CLOSE,
                    windows::Win32::Foundation::WPARAM(0),
                    windows::Win32::Foundation::LPARAM(0),
                );
            }
            None
        }
        "tray" => {
            let item = match cmd["item"].as_str().unwrap_or("") {
                "open" => super::phone_tray::MENU_OPEN,
                "stop" => super::phone_tray::MENU_STOP,
                "quit" => super::phone_tray::MENU_QUIT,
                _ => 0,
            };
            super::phone_tray::act(app.win.hwnd, item, &app.win.sender());
            None
        }
        _ => None,
    };
    if let Some(h) = hit {
        app.phone_act(&h, cx);
    }
    // (pictures: Settings, scrolled to the Phone group)
    if cmd["reveal"].as_bool() == Some(true) {
        if app.view != View::Settings {
            app.go(View::Settings, cx);
        }
        app.phone.reveal = true;
        cx.repaint();
    }
    let status = app.phone_status();
    let sleep = app.phone_sleep();
    let visible = unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(app.win.hwnd).as_bool() };
    let tray = super::phone_tray::IN_TRAY.load(std::sync::atomic::Ordering::SeqCst);
    let Some(svc) = &app.phone.svc else { return serde_json::json!({ "on": false, "keep": app.phone.keep, "visible": visible, "tray": tray }) };
    let v = svc.view();
    serde_json::json!({
        "on": true,
        "status": format!("{:?}", v.status),
        "text": status,
        "qr": v.qr.as_ref().map(|q| q.0.clone()),
        "ask": v.ask,
        "phones": v.phones.iter().map(|p| serde_json::json!({ "id": p.0, "name": p.1 })).collect::<Vec<_>>(),
        "last_end": v.last_end,
        "wrong": v.wrong,
        "view": format!("{:?}", app.view),
        "via_relay": v.via_relay,
        "keep": app.phone.keep,
        "visible": visible,
        "tray": tray,
        "sleep": sleep,
        "pid": std::process::id(),
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn days() {
        // (around noon UTC: the same day in nearly every time zone)
        assert_eq!(super::day(951_825_600), "2000-02-29");
        assert_eq!(super::day(1_796_644_800), "2026-12-07");
    }

    #[test]
    fn the_qr_code_holds_the_whole_address() {
        let url = format!("https://plumeweb.netlify.app/musique#link=1.{}.{}", "ab".repeat(16), "A".repeat(43));
        let (m, n) = super::qr_modules(&url).unwrap();
        assert_eq!(m.len(), n * n);
        assert!(n <= 57, "small enough for a camera at 220 px: {n}");
    }
}
