//! Test socket: a script drives Plume Snap without the user's mouse, keyboard or screen. Only in a `--features test-hook`
//! build, and only when PLUME_SNAP_TEST_PORT is set. One JSON command per line on 127.0.0.1, one answer per line.
//!   {"cmd":"state"}                              the window, the settings, the history, the recording
//!   {"cmd":"hits"}                               the clickable elements of the main window
//!   {"cmd":"click","id":"Nav(History)"}          a click on one of them ("right":true: the right button)
//!   {"cmd":"key","vk":46,"ctrl":true}            a key of the main window
//!   {"cmd":"print_key","ctrl":true}              Print Screen let go of, with what is held
//!   {"cmd":"type","text":"…"}                    text in the search
//!   {"cmd":"scroll","y":300}
//!   {"cmd":"set","key":"notice","value":false}   a setting
//!   {"cmd":"ask","args":["--area"]}              what a second launch asks
//!   {"cmd":"stage"}                              the frozen screen: area, tools, notes, bars, times
//!   {"cmd":"mouse","do":"down|move|up|dclick|right","x":0,"y":0}   the pointer on the frozen screen, in pixels of the desktop
//!   {"cmd":"press","id":"Copy"}                  a button of its bars
//!   {"cmd":"stage_key","vk":13,"ctrl":true}, {"cmd":"stage_type","text":"…"}, {"cmd":"stage_wheel","dy":1}
//!   {"cmd":"card"}, {"cmd":"card_press","i":0}   the small window that speaks
//!   {"cmd":"windows"}                            every window of the program: title, place, handle
//!   {"cmd":"with","at":0,"what":"editor|pin|bar",…}   `x`, `y`, `do`, `vk`: an event for one of the other windows
//!   {"cmd":"copied"}                             the last thing that would have been on the clipboard
//! No picture of the real screen is ever kept by a test: see `screen::fake`.

use crate::{
    cli::Ask,
    clip,
    keys::Hotkey,
    print,
    settings::Settings,
    stage::over,
    sys,
    ui::{App, card::CardWin, editor::Editor, pin::Pin},
};
use plume_ui::{Button, Cx, Event, Handler, Mods, Sender, Window, pt};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    sync::mpsc,
    time::{Duration, Instant},
};

pub fn start(win: Window) {
    let Some(port) = std::env::var("PLUME_SNAP_TEST_PORT").ok().and_then(|p| p.parse::<u16>().ok()) else { return };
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

fn run(sender: &Sender, line: &str) -> String {
    let Ok(cmd) = serde_json::from_str::<Value>(line) else { return json!({ "error": "bad json" }).to_string() };
    let (tx, rx) = mpsc::channel();
    let sent = sender.send(move |h, cx| {
        let out = match h.as_any().downcast_mut::<App>() {
            Some(app) => command(app, &cmd, cx),
            None => json!({ "error": "no app" }),
        };
        let _ = tx.send(out);
    });
    if !sent {
        return json!({ "error": "closed" }).to_string();
    }
    rx.recv_timeout(Duration::from_secs(20)).unwrap_or_else(|_| json!({ "error": "timeout" })).to_string()
}

fn mods(cmd: &Value) -> Mods {
    let on = |k: &str| cmd[k].as_bool().unwrap_or(false);
    Mods { ctrl: on("ctrl"), shift: on("shift"), alt: on("alt") }
}

fn ok() -> Value {
    json!({ "ok": true })
}

/// The pointer in a window, at a place of the desktop in pixels.
fn mouse(w: Window, cmd: &Value) {
    let (x, y) = (cmd["x"].as_f64().unwrap_or(0.0) as f32, cmd["y"].as_f64().unwrap_or(0.0) as f32);
    let what = cmd["do"].as_str().unwrap_or("move").to_string();
    let m = mods(cmd);
    w.with(|h, cx| {
        let Some(r) = sys::window_rect(w.hwnd) else { return };
        let p = pt((x - r.x as f32) / cx.scale, (y - r.y as f32) / cx.scale);
        let down = |button, clicks| Event::MouseDown { p, button, clicks, mods: m };
        let up = |button| Event::MouseUp { p, button, mods: m };
        match what.as_str() {
            "down" => h.event(down(Button::Left, 1), cx),
            "up" => h.event(up(Button::Left), cx),
            "dclick" => h.event(down(Button::Left, 2), cx),
            "right" => {
                h.event(down(Button::Right, 1), cx);
                h.event(up(Button::Right), cx);
            }
            "wheel" => h.event(Event::Wheel { p, dx: 0.0, dy: cmd["dy"].as_f64().unwrap_or(1.0) as f32, mods: m }, cx),
            "click" => {
                h.event(Event::MouseMove { p, mods: m }, cx);
                h.event(down(Button::Left, 1), cx);
                h.event(up(Button::Left), cx);
            }
            _ => h.event(Event::MouseMove { p, mods: m }, cx),
        }
    });
}

fn key(w: Window, cmd: &Value) {
    let vk = cmd["vk"].as_u64().unwrap_or(0) as u16;
    let m = mods(cmd);
    w.with(|h, cx| h.event(Event::Key { vk, mods: m, repeat: false }, cx));
}

/// The window of the frozen screen under a place of the desktop.
fn over_at(cmd: &Value) -> Option<Window> {
    let list = over::windows();
    let (x, y) = (cmd["x"].as_i64().unwrap_or(0) as i32, cmd["y"].as_i64().unwrap_or(0) as i32);
    list.iter().find(|w| sys::window_rect(w.hwnd).is_some_and(|r| r.contains(x, y))).or(list.first()).copied()
}

fn command(app: &mut App, cmd: &Value, cx: &mut Cx) -> Value {
    match cmd["cmd"].as_str().unwrap_or("") {
        "state" => state(app),
        "hits" => json!(app.hits.iter().map(|(r, id)| json!({ "id": format!("{id:?}"), "rect": [r.x, r.y, r.w, r.h] })).collect::<Vec<_>>()),
        "click" => {
            let want = cmd["id"].as_str().unwrap_or("");
            let Some(r) = app.hits.rect_of(|id| format!("{id:?}") == want) else { return json!({ "error": "no such target" }) };
            let p = pt(r.x + r.w / 2.0, r.y + r.h / 2.0);
            let button = if cmd["right"].as_bool().unwrap_or(false) { Button::Right } else { Button::Left };
            let mods = Mods::default();
            app.event(Event::MouseMove { p, mods }, cx);
            app.event(Event::MouseDown { p, button, clicks: 1, mods }, cx);
            app.event(Event::MouseUp { p, button, mods }, cx);
            ok()
        }
        "key" => {
            app.event(Event::Key { vk: cmd["vk"].as_u64().unwrap_or(0) as u16, mods: mods(cmd), repeat: false }, cx);
            ok()
        }
        "print_key" => {
            let on = |k: &str| cmd[k].as_bool().unwrap_or(false);
            app.print_typed(Hotkey { ctrl: on("ctrl"), shift: on("shift"), alt: on("alt"), win: on("win"), vk: 0 }, cx);
            ok()
        }
        "type" => {
            let text = cmd["text"].as_str().unwrap_or("").to_string();
            if app.searching {
                app.win.edit_set_text(&text);
                app.event(Event::EditChanged(text), cx);
            }
            ok()
        }
        "scroll" => {
            app.scroll = cmd["y"].as_f64().unwrap_or(0.0) as f32;
            cx.repaint();
            ok()
        }
        "set" => {
            let mut s = serde_json::to_value(&app.set).unwrap_or_default();
            s[cmd["key"].as_str().unwrap_or("")] = cmd["value"].clone();
            match serde_json::from_value::<Settings>(s) {
                Ok(new) => {
                    app.set = new;
                    app.save();
                    crate::i18n::set(&app.set.lang);
                    app.new_look(cx);
                    ok()
                }
                Err(e) => json!({ "error": e.to_string() }),
            }
        }
        "ask" => {
            let args: Vec<String> = cmd["args"].as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect()).unwrap_or_default();
            app.ask(Ask::parse(&args), Instant::now(), cx);
            ok()
        }
        "hotkey" => {
            app.hotkey(cmd["id"].as_i64().unwrap_or(1) as i32, Instant::now(), cx);
            ok()
        }
        "stage" => stage(),
        "mouse" => {
            if let Some(w) = over_at(cmd) {
                mouse(w, cmd);
            }
            ok()
        }
        "press" => {
            let want = cmd["id"].as_str().unwrap_or("").to_string();
            for w in over::windows() {
                let at = w.with(|h, _| over::button(h, &want)).flatten();
                if let Some(p) = at {
                    let r = sys::window_rect(w.hwnd).unwrap_or_default();
                    let k = w.scale();
                    mouse(w, &json!({ "do": "click", "x": r.x as f32 + p.x * k, "y": r.y as f32 + p.y * k }));
                    return ok();
                }
            }
            json!({ "error": "no such button" })
        }
        "stage_key" => {
            if let Some(w) = over::windows().first() {
                key(*w, cmd);
            }
            ok()
        }
        "stage_type" => {
            if let Some(w) = over::windows().first() {
                for ch in cmd["text"].as_str().unwrap_or("").chars() {
                    w.with(|h, cx| h.event(Event::Char(ch), cx));
                }
            }
            ok()
        }
        "card" => app
            .card
            .filter(crate::ui::alive)
            .and_then(|w| w.with(|h, _| h.as_any().downcast_mut::<CardWin>().map(|c| c.describe())).flatten())
            .unwrap_or(Value::Null),
        "card_press" => {
            let i = cmd["i"].as_u64().unwrap_or(0) as usize;
            let done = app.card.filter(crate::ui::alive).and_then(|w| w.with(|h, cx| h.as_any().downcast_mut::<CardWin>().is_some_and(|c| c.press(i, cx))));
            json!({ "ok": done.unwrap_or(false) })
        }
        "windows" => {
            let one = |what: &str, w: &Window| {
                let r = sys::window_rect(w.hwnd).unwrap_or_default();
                json!({ "what": what, "hwnd": w.hwnd.0 as i64, "rect": [r.x, r.y, r.w, r.h], "scale": w.scale() })
            };
            let live = crate::ui::alive;
            let mut out = vec![one("main", &app.win)];
            out.extend(over::windows().iter().map(|w| one("over", w)));
            out.extend(app.card.iter().filter(|w| live(w)).map(|w| one("card", w)));
            out.extend(app.pins.iter().filter(|w| live(w)).map(|w| one("pin", w)));
            out.extend(app.others.iter().filter(|w| live(w)).map(|w| one("other", w)));
            out.extend(app.going.iter().flat_map(|g| g.windows()).filter(|w| live(w)).map(|w| one("record", w)));
            json!(out)
        }
        "with" => {
            let hwnd = cmd["hwnd"].as_i64().unwrap_or(0) as isize;
            let all = app.pins.iter().chain(&app.others).chain(&app.card).chain(app.going.iter().flat_map(|g| g.windows())).copied();
            let Some(w) = all.filter(crate::ui::alive).find(|w| w.hwnd.0 as isize == hwnd) else { return json!({ "error": "no such window" }) };
            if cmd["vk"].is_u64() {
                key(w, cmd);
            } else if cmd["do"].is_string() {
                mouse(w, cmd);
            }
            w.with(|h, _| {
                if let Some(e) = h.as_any().downcast_mut::<Editor>() {
                    let s = &e.stage;
                    json!({ "area": s.area, "notes": s.board.doc().notes.len(), "words": s.words, "unsaved": s.board.work.unsaved() })
                } else if let Some(p) = h.as_any().downcast_mut::<Pin>() {
                    json!({ "zoom": p.state().0, "seen": p.state().1 })
                } else {
                    Value::Null
                }
            })
            .unwrap_or(Value::Null)
        }
        "copied" => json!(clip::fake::last()),
        "printed" => json!(print::ASKED.with(|a| a.get())),
        c => json!({ "error": format!("unknown command {c}") }),
    }
}

fn stage() -> Value {
    let times = over::TIMES.with(|t| *t.borrow());
    let buttons: Vec<String> = over::windows().iter().filter_map(|w| w.with(|h, _| over::buttons(h))).flatten().collect();
    over::with(|s| {
        json!({
            "area": s.area, "tool": s.board.tool.map(|t| format!("{t:?}")), "notes": s.board.doc().notes.len(), "typing": s.board.typing.is_some(),
            "chosen": s.board.chosen, "color": s.board.color, "thick": s.board.thick, "recording": s.recording, "words": s.words,
            "wins": s.wins.len(), "buttons": buttons, "times": times,
        })
    })
    .unwrap_or(json!({ "closed": true, "times": times }))
}

fn state(app: &mut App) -> Value {
    json!({
        "page": format!("{:?}", app.page),
        "visible": sys::visible(app.win.hwnd),
        "hwnd": app.win.hwnd.0 as i64,
        "set": serde_json::to_value(&app.set).unwrap_or_default(),
        "history": serde_json::to_value(&app.history.items).unwrap_or_default(),
        "found": app.found(),
        "sel": app.sel,
        "menu": app.menu.as_ref().map(|m| m.lines.iter().map(|l| l.as_ref().map(|l| l.label.clone())).collect::<Vec<_>>()),
        "toast": app.toast.as_ref().map(|t| t.0.clone()),
        "recording": app.going.as_ref().map(|g| json!({ "secs": g.ctl.seconds(), "paused": g.ctl.paused(), "memory": g.ctl.memory.load(std::sync::atomic::Ordering::Relaxed) })),
        "scroll": app.scroll, "content_h": app.content_h, "view_h": app.view_h,
        "typing_key": app.typing_key, "keys_on": app.keys_on,
    })
}
