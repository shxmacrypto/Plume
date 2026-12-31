//! Test socket: a script drives the launcher without the user's mouse or keyboard. Only in a `--features test-hook`
//! build, and only when PLUME_LAUNCHER_TEST_PORT is set. One JSON command per line on 127.0.0.1, one answer per line.
//! In this mode nothing is opened, copied or registered for real (see `sys::set_test_mode`).
//!   {"cmd":"state"}                       the box's state (results, selection, time to show…)
//!   {"cmd":"show"}                        brings the box up without taking the keyboard
//!   {"cmd":"hide"}
//!   {"cmd":"type","text":"…"}             text in the search field
//!   {"cmd":"key","vk":40,"ctrl":false}    a key (Enter 13, Esc 27, Up 38, Down 40, Tab 9)
//!   {"cmd":"hits"}                        clickable elements and their rectangles
//!   {"cmd":"click","id":"Row(1)"}         a click on an element (its name as `hits` gives it)
//!   {"cmd":"set","key":"theme","value":"light"}   a setting
//!   {"cmd":"settings"}                    opens the settings window
//!   {"cmd":"swin","sub":"state|hits|click|key|type|ekey|shot", …}   the same, in the settings window
//!   {"cmd":"shot","file":"C:/…/a.bmp"}    a picture of the box, taken where it is drawn (also "swin"); it is there once it is whole
//!   {"cmd":"rebuild"}                     rebuilds the file index
//!   {"cmd":"quit"}

use crate::{
    settings::Settings,
    settings_ui::{self, SettingsApp},
    sys,
    ui::{App, Shared, with_app},
};
use plume_ui::{Button, Canvas, Event, Gfx, Handler, Mods, Sender, Window, pt};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    rc::Rc,
    sync::{atomic::Ordering, mpsc},
    time::Duration,
};

thread_local! {
    /// The picture asked: its file, of the settings window or of the box.
    static SHOT: std::cell::RefCell<Option<(std::path::PathBuf, bool)>> = const { std::cell::RefCell::new(None) };
    static CTX: std::cell::RefCell<Option<(Rc<Gfx>, Rc<Shared>)>> = const { std::cell::RefCell::new(None) };
}

pub fn start(win: Window, gfx: Rc<Gfx>, sh: Rc<Shared>) {
    let Some(port) = std::env::var("PLUME_LAUNCHER_TEST_PORT").ok().and_then(|p| p.parse::<u16>().ok()) else { return };
    CTX.with(|c| *c.borrow_mut() = Some((gfx, sh)));
    let sender = win.sender();
    std::thread::spawn(move || {
        let Ok(listener) = TcpListener::bind(("127.0.0.1", port)) else { return };
        for stream in listener.incoming().flatten() {
            let Ok(read) = stream.try_clone() else { continue };
            let mut out = stream;
            let mut reader = BufReader::new(read);
            let mut line = String::new();
            loop {
                line.clear();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    break;
                }
                if writeln!(out, "{}", run(&sender, line.trim())).is_err() {
                    break;
                }
            }
        }
    });
}

/// At the end of an image: a picture of it (a .bmp file), when one was asked of this window.
pub fn shoot(c: &mut Canvas, settings: bool) {
    let Some((file, _)) = SHOT.with(|s| s.borrow_mut().take_if(|s| s.1 == settings)) else { return };
    let Some((w, h, px)) = c.picture() else { return };
    let mut out = b"BM".to_vec();
    // (the height below zero: the rows from the top)
    for v in [54 + px.len() as u32, 0, 54, 40, w, (h as i32).wrapping_neg() as u32, 1 | 32 << 16, 0, px.len() as u32, 0, 0, 0, 0] {
        out.extend(v.to_le_bytes());
    }
    out.extend(px);
    let tmp = file.with_extension("tmp");
    if std::fs::File::create(&tmp).and_then(|mut f| f.write_all(&out)).is_ok() {
        let _ = std::fs::rename(&tmp, &file);
    }
}

fn ask_shot(cmd: &Value, settings: bool, cx: &mut plume_ui::Cx) -> Value {
    SHOT.with(|s| *s.borrow_mut() = cmd["file"].as_str().map(|f| (f.into(), settings)));
    cx.repaint();
    json!({ "ok": true })
}

/// Runs `f` on the interface thread, in the window behind `sender`, and waits for its answer.
fn ask(sender: &Sender, f: impl FnOnce(&mut dyn Handler, &mut plume_ui::Cx) -> Value + Send + 'static) -> Value {
    let (tx, rx) = mpsc::channel();
    let sent = sender.send(move |h, cx| {
        let _ = tx.send(f(h, cx));
    });
    if !sent {
        return json!({ "error": "window closed" });
    }
    rx.recv_timeout(Duration::from_secs(30)).unwrap_or_else(|_| json!({ "error": "timeout" }))
}

fn click_at(h: &mut dyn Handler, r: plume_ui::Rect, cx: &mut plume_ui::Cx) {
    let p = pt(r.x + r.w / 2.0, r.y + r.h / 2.0);
    let mods = Mods::default();
    h.event(Event::MouseMove { p, mods }, cx);
    h.event(Event::MouseDown { p, button: Button::Left, clicks: 1, mods }, cx);
    h.event(Event::MouseUp { p, button: Button::Left, mods }, cx);
}

fn run(sender: &Sender, line: &str) -> String {
    let Ok(cmd) = serde_json::from_str::<Value>(line) else { return json!({ "error": "bad json" }).to_string() };
    if cmd["cmd"] == "swin" {
        // the settings window has its own sender
        let target = ask(sender, |h, _| json!(with_app(h).and_then(|a| a.sh.settings_win.get()).map(|w| w.hwnd.0 as isize)));
        let Some(hwnd) = target.as_i64() else { return json!({ "error": "settings window not open" }).to_string() };
        let win = Window { hwnd: windows::Win32::Foundation::HWND(hwnd as _) };
        return ask(&win.sender(), move |h, cx| match h.as_any().downcast_mut::<SettingsApp>() {
            Some(s) => settings_cmd(s, &cmd, cx),
            None => json!({ "error": "no settings window" }),
        })
        .to_string();
    }
    ask(sender, move |h, cx| match with_app(h) {
        Some(app) => popup_cmd(app, &cmd, cx),
        None => json!({ "error": "no app" }),
    })
    .to_string()
}

fn popup_cmd(app: &mut App, cmd: &Value, cx: &mut plume_ui::Cx) -> Value {
    match cmd["cmd"].as_str().unwrap_or("") {
        "state" => state(app),
        "show" => {
            app.show(cmd["activate"].as_bool().unwrap_or(false), cx);
            json!({ "ok": true })
        }
        "hide" => {
            app.hide(cx);
            json!({ "ok": true })
        }
        // forgets where the real mouse is (no hover highlight in screenshots)
        "unhover" => {
            app.event(Event::MouseLeave, cx);
            json!({ "ok": true })
        }
        "type" => {
            let text = cmd["text"].as_str().unwrap_or("").to_string();
            app.win.edit_set_text(&text);
            app.event(Event::EditChanged(text), cx);
            json!({ "ok": true })
        }
        "key" => {
            let vk = cmd["vk"].as_u64().unwrap_or(0) as u16;
            let on = |k: &str| cmd[k].as_bool().unwrap_or(false);
            let mods = Mods { ctrl: on("ctrl"), shift: on("shift"), alt: on("alt") };
            // the keys the field keeps for itself reach the box another way (`sys::watch_field`)
            if matches!(vk, 0x0D | 0x1B | 0x09 | 0x26 | 0x28) {
                app.event(Event::EditKey { vk, mods }, cx);
            } else {
                app.on_key(vk, mods, true, cx);
            }
            json!({ "ok": true })
        }
        "hits" => json!(app.hits.iter().map(|(r, id)| json!({ "id": format!("{id:?}"), "rect": [r.x, r.y, r.w, r.h] })).collect::<Vec<_>>()),
        "rclick" => {
            let want = cmd["id"].as_str().unwrap_or("").to_string();
            let Some(r) = app.hits.rect_of(|id| format!("{id:?}") == want) else { return json!({ "error": "no such target" }) };
            app.event(Event::MouseDown { p: pt(r.x + r.w / 2.0, r.y + r.h / 2.0), button: Button::Right, clicks: 1, mods: Mods::default() }, cx);
            json!({ "ok": true })
        }
        "click" => {
            let want = cmd["id"].as_str().unwrap_or("").to_string();
            match app.hits.rect_of(|id| format!("{id:?}") == want) {
                Some(r) => {
                    click_at(app, r, cx);
                    json!({ "ok": true })
                }
                None => json!({ "error": "no such target" }),
            }
        }
        "set" => {
            let mut s = serde_json::to_value(&*app.sh.set.borrow()).unwrap_or_default();
            s[cmd["key"].as_str().unwrap_or("")] = cmd["value"].clone();
            match serde_json::from_value::<Settings>(s) {
                Ok(new) => {
                    let hold = app.sh.set.borrow().hold;
                    *app.sh.set.borrow_mut() = Settings { hold, ..new };
                    app.sh.set.borrow().save();
                    app.sh.files.set_on(app.sh.set.borrow().files);
                    crate::i18n::set(&app.sh.set.borrow().lang);
                    app.theme = crate::ui::theme_for(&app.sh.set.borrow());
                    if app.visible {
                        app.refresh(true, cx);
                    }
                    json!({ "ok": true })
                }
                Err(e) => json!({ "error": e.to_string() }),
            }
        }
        "settings" => {
            app.hide(cx);
            cx.after(|_| {
                CTX.with(|c| {
                    if let Some((gfx, sh)) = c.borrow().as_ref() {
                        settings_ui::open(gfx, sh, false);
                    }
                })
            });
            json!({ "ok": true })
        }
        "shot" => ask_shot(cmd, false, cx),
        "rebuild" => {
            app.sh.files.rebuild();
            json!({ "ok": true })
        }
        "quit" => {
            app.quit(cx);
            json!({ "ok": true })
        }
        _ => json!({ "error": "unknown command" }),
    }
}

fn settings_cmd(s: &mut SettingsApp, cmd: &Value, cx: &mut plume_ui::Cx) -> Value {
    match cmd["sub"].as_str().unwrap_or("") {
        "state" => json!({
            "capturing": s.capturing,
            "note": s.note,
            "draft": s.draft.as_ref().map(|d| json!([d.text[0], d.text[1], d.field, d.wrong.map(|w| format!("{w:?}"))])),
            "hwnd": s.win.hwnd.0 as isize,
            "autostart": sys::autostart(),
            // the language list: open, its lines as drawn, and a text of the window in the language in use
            "lang_open": s.lang_open,
            "lang_list": s.hits.iter().filter_map(|(_, id)| match id {
                settings_ui::Hit::Lang(i) => settings_ui::lang_choices().get(*i).map(|l| l.1),
                _ => None,
            }).collect::<Vec<_>>(),
            "lang": plume_ui::lang::current().code(),
            "text": crate::i18n::tr("Settings"),
            "accent": plume_ui::look::hex(s.accent()),
            "scale": s.win.scale(),
        }),
        "type" => {
            let text = cmd["text"].as_str().unwrap_or("").to_string();
            s.win.edit_set_text(&text);
            s.event(Event::EditChanged(text), cx);
            json!({ "ok": true })
        }
        "ekey" => {
            s.event(Event::EditKey { vk: cmd["vk"].as_u64().unwrap_or(13) as u16, mods: Mods::default() }, cx);
            json!({ "ok": true })
        }
        "hits" => json!(s.hits.iter().map(|(r, id)| json!({ "id": format!("{id:?}"), "rect": [r.x, r.y, r.w, r.h] })).collect::<Vec<_>>()),
        "click" => {
            let want = cmd["id"].as_str().unwrap_or("").to_string();
            match s.hits.iter().rev().find(|(_, id)| format!("{id:?}") == want).map(|(_, id)| *id) {
                Some(hit) => {
                    s.click(hit, cx);
                    json!({ "ok": true })
                }
                None => json!({ "error": "no such target" }),
            }
        }
        "key" => {
            let vk = cmd["vk"].as_u64().unwrap_or(0) as u16;
            let mods = Mods {
                ctrl: cmd["ctrl"].as_bool().unwrap_or(false),
                shift: cmd["shift"].as_bool().unwrap_or(false),
                alt: cmd["alt"].as_bool().unwrap_or(false),
            };
            s.event(Event::Key { vk, mods, repeat: false }, cx);
            json!({ "ok": true })
        }
        "front" => {
            use windows::Win32::UI::WindowsAndMessaging::{HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos};
            let on = cmd["on"].as_bool().unwrap_or(true);
            unsafe {
                let _ = SetWindowPos(s.win.hwnd, Some(if on { HWND_TOPMOST } else { HWND_NOTOPMOST }), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            json!({ "ok": true })
        }
        "scroll" => {
            s.event(Event::Wheel { p: pt(10.0, 100.0), dx: 0.0, dy: cmd["dy"].as_f64().unwrap_or(-3.0) as f32, mods: Mods::default() }, cx);
            json!({ "ok": true })
        }
        "shot" => ask_shot(cmd, true, cx),
        "close" => {
            s.win.close();
            json!({ "ok": true })
        }
        _ => json!({ "error": "unknown command" }),
    }
}

fn state(app: &mut App) -> Value {
    let f = &app.sh.files;
    json!({
        "visible": app.visible,
        "on_screen": sys::visible(app.win.hwnd),
        "query": app.query,
        "rows": app.rows.iter().map(|r| json!({ "kind": format!("{:?}", r.kind), "title": r.title, "sub": r.sub, "target": r.target })).collect::<Vec<_>>(),
        "sel": app.sel,
        "top": app.top(),
        "actions_open": app.acts.as_ref().map(|a| a.iter().map(|e| json!([e.label, e.keys])).collect::<Vec<_>>()),
        "action": app.act_sel,
        "notice": app.notice,
        "naming": app.naming.as_ref().map(|n| n.text.clone()),
        "windows": app.open.len(),
        "list_max": app.list_max,
        "show_ms": app.show_ms,
        "shows": app.shows,
        "height": app.height,
        "apps": app.apps.len(),
        "apps_ready": app.apps_ready,
        "file_hits": app.file_hits.len(),
        "files": { "count": f.count.load(Ordering::Relaxed), "building": f.building.load(Ordering::Relaxed), "built": f.built.load(Ordering::Relaxed) },
        "history": app.sh.history.borrow().picks.len(),
        "hotkey": app.sh.set.borrow().hotkey,
        "hotkey_ok": app.sh.hotkey_ok.get(),
        "settings": serde_json::to_value(&*app.sh.set.borrow()).unwrap_or_default(),
        "settings_open": app.sh.settings_win.get().map(|w| w.hwnd.0 as isize),
        "actions": sys::actions(),
        "dark": app.theme.dark,
        // the look, the size and the language it follows Plume Suite with, a text in that language, the icons kept
        "accent": plume_ui::look::hex(app.theme.accent),
        "scale": app.win.scale(),
        "lang": plume_ui::lang::current().code(),
        "text": crate::i18n::tr("Settings"),
        "icons": app.icons_kept(),
        "hwnd": app.win.hwnd.0 as isize,
    })
}
