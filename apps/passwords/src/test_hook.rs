//! Test socket: a script drives the window without the user's mouse or keyboard. Only in a `--features test-hook`
//! build, and only when PLUME_PASSWORDS_TEST_PORT is set. One JSON command per line on 127.0.0.1, one answer per line.
//! The answers never hold a secret: passwords, codes and notes appear only as lengths.
//!   {"cmd":"state"}                         the window's state
//!   {"cmd":"hits"}                          clickable elements and their rectangles
//!   {"cmd":"click","id":"Nav(Generator)"}   a click on an element (its name as `hits` gives it)
//!   {"cmd":"rclick","id":"…"}               a right click
//!   {"cmd":"type","text":"…"}               text in the open field
//!   {"cmd":"key","vk":13}                   a key (to the open field for Enter, Esc and Tab)
//!   {"cmd":"hotkey","title":"…"}            the auto-type shortcut, as if pressed in a window with this title
//!   {"cmd":"other","title":"…"}             as if the last window in front (not ours) had this title (null: the real one)
//!   {"cmd":"set","key":"autolock_min","value":5}   a setting
//!   {"cmd":"import","path":"…"}             imports a CSV file
//!   {"cmd":"restore","path":"…"}            opens the "Restore from a backup" box for this file (as the file picker would)
//!   {"cmd":"select","i":0}                  selects the n-th row of the list
//!   {"cmd":"scroll","y":200}                scrolls the page
//!   {"cmd":"wheel","x":100,"y":400,"dy":-1} the mouse wheel, at a point of the window
//!   {"cmd":"clipboard_now"}                 the time to clear a copied password has come
//!   {"cmd":"hide"}                          as if the window's close button had hidden it
//!   {"cmd":"end_session"}                   as if Windows were closing
//!   {"cmd":"lock"}  {"cmd":"quit"}
//!   {"cmd":"shot","file":"C:/a.bmp"}        a picture of the window, taken where it is drawn (nothing on the screen is
//!                                           needed); the file is there once it is whole
//!   {"cmd":"series","folder":"C:/b","n":60} a picture of the bar under the 2FA code at each of the next n images

use crate::ui::{App, F};
use plume_ui::{Button, Canvas, Event, Handler, Mods, Sender, Window, pt};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    rc::Rc,
    sync::mpsc,
    time::Duration,
};

pub fn start(win: Window, quitting: Rc<Cell<bool>>) {
    let Some(port) = std::env::var("PLUME_PASSWORDS_TEST_PORT").ok().and_then(|p| p.parse::<u16>().ok()) else { return };
    // the window hook's "really quit" flag stays on this thread: the app reads `quitting` from it
    QUIT.with(|q| *q.borrow_mut() = Some(quitting));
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

thread_local! {
    /// A series of pictures: the folder, how many are made, how many are wanted.
    static SERIES: std::cell::RefCell<Option<(std::path::PathBuf, u32, u32)>> = const { std::cell::RefCell::new(None) };
    static SHOT: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
    static QUIT: std::cell::RefCell<Option<Rc<Cell<bool>>>> = const { std::cell::RefCell::new(None) };
}

/// At the end of an image: a picture of it (a plain .bmp), when one was asked. `bar`: the bar under the 2FA code, for a
/// series of pictures of it.
pub fn shoot(c: &mut Canvas, bar: Option<plume_ui::Rect>) {
    if let Some(bar) = bar
        && let Some(file) = SERIES.with(|s| {
            let mut s = s.borrow_mut();
            let (folder, made, wanted) = s.as_mut().filter(|s| s.1 < s.2)?;
            *made += 1;
            Some(folder.join(format!("{made:04}-{}-{wanted}.bmp", crate::vault::now_ms())))
        })
    {
        let s = c.scale();
        let at = |v: f32| (v * s).round() as u32;
        save(c, file, Some((at(bar.x - 4.0), at(bar.y - 9.0), at(bar.w + 50.0), at(bar.h + 18.0))));
    }
    if let Some(file) = SHOT.with(|s| s.borrow_mut().take()) {
        save(c, file, None);
    }
}

/// The picture, or a part of it (x, y, width, height in pixels).
fn save(c: &mut Canvas, file: std::path::PathBuf, part: Option<(u32, u32, u32, u32)>) {
    let Some((mut w, mut h, mut px)) = c.picture() else { return };
    if let Some((x, y, pw, ph)) = part.filter(|p| p.0 + p.2 <= w && p.1 + p.3 <= h) {
        let row = |k: u32| ((k * w + x) * 4) as usize;
        px = (y..y + ph).flat_map(|k| px[row(k)..row(k) + (pw * 4) as usize].to_vec()).collect();
        (w, h) = (pw, ph);
    }
    let mut b = b"BM".to_vec();
    // (the heads of the file and of the picture: 54 bytes, rows from the top, 32 bits)
    for v in [54 + px.len() as u32, 0, 54, 40, w, (h as i32).wrapping_neg() as u32, 1 | 32 << 16, 0, px.len() as u32, 0, 0, 0, 0] {
        b.extend(v.to_le_bytes());
    }
    b.extend(px);
    // (not here: a disk busy with something else would make the next image late)
    std::thread::spawn(move || {
        let part = file.with_extension("part");
        if std::fs::write(&part, b).is_ok() {
            let _ = std::fs::rename(part, file);
        }
    });
}

fn click(app: &mut App, want: &str, right: bool, cx: &mut plume_ui::Cx) -> Value {
    match app.hits.rect_of(|id| format!("{id:?}") == want) {
        Some(r) => {
            let p = pt(r.x + r.w / 2.0, r.y + r.h / 2.0);
            let mods = Mods::default();
            let button = if right { Button::Right } else { Button::Left };
            app.event(Event::MouseMove { p, mods }, cx);
            app.event(Event::MouseDown { p, button, clicks: 1, mods }, cx);
            if !right {
                app.event(Event::MouseUp { p, button, mods }, cx);
            }
            json!({ "ok": true })
        }
        None => json!({ "error": "no such target" }),
    }
}

fn run(sender: &Sender, line: &str) -> String {
    let Ok(cmd) = serde_json::from_str::<Value>(line) else { return json!({ "error": "bad json" }).to_string() };
    let (tx, rx) = mpsc::channel();
    let sent = sender.send(move |h, cx| {
        let out = match h.as_any().downcast_mut::<App>() {
            Some(app) => match cmd["cmd"].as_str().unwrap_or("") {
                "state" => state(app),
                "hits" => json!(app.hits.iter().map(|(r, id)| json!({ "id": format!("{id:?}"), "rect": [r.x, r.y, r.w, r.h] })).collect::<Vec<_>>()),
                "click" => click(app, cmd["id"].as_str().unwrap_or(""), false, cx),
                "rclick" => click(app, cmd["id"].as_str().unwrap_or(""), true, cx),
                "type" => {
                    if app.edit_shown.is_none() {
                        json!({ "error": "no open field" })
                    } else if app.edit_for != app.edit_shown {
                        // the field moves at the next painting: ask again
                        {
                            cx.repaint();
                            json!({ "error": "wait", "for": format!("{:?}", app.edit_for), "shown": format!("{:?}", app.edit_shown), "paints": app.paints })
                        }
                    } else {
                        let text = cmd["text"].as_str().unwrap_or("").to_string();
                        app.win.edit_set_text(&text);
                        app.event(Event::EditChanged(text), cx);
                        json!({ "ok": true })
                    }
                }
                "key" => {
                    let vk = cmd["vk"].as_u64().unwrap_or(0) as u16;
                    let mods = Mods { ctrl: cmd["ctrl"].as_bool().unwrap_or(false), shift: cmd["shift"].as_bool().unwrap_or(false), alt: false };
                    if app.win.edit_visible() && matches!(vk, 0x0D | 0x1B | 0x09) {
                        app.event(Event::EditKey { vk, mods }, cx);
                    } else {
                        app.event(Event::Key { vk, mods, repeat: false }, cx);
                    }
                    json!({ "ok": true })
                }
                "other" => {
                    app.fake_other = cmd["title"].as_str().map(|t| (0, t.to_string()));
                    json!({ "ok": true })
                }
                "hotkey" => {
                    app.on_hotkey(0, cmd["title"].as_str().unwrap_or("").to_string(), cx);
                    json!({ "ok": true })
                }
                "set" => {
                    let k = cmd["key"].as_str().unwrap_or("");
                    let mut s = serde_json::to_value(&app.set).unwrap_or_default();
                    s[k] = cmd["value"].clone();
                    match serde_json::from_value::<crate::settings::Settings>(s) {
                        Ok(mut new) => {
                            // (not in the file: kept as it was)
                            new.hold = app.set.hold;
                            app.set = new;
                            app.settings_changed(cx);
                            json!({ "ok": true })
                        }
                        Err(e) => json!({ "error": e.to_string() }),
                    }
                }
                "import" => {
                    let p = std::path::PathBuf::from(cmd["path"].as_str().unwrap_or(""));
                    app.import_csv(&p, cx);
                    json!({ "ok": true })
                }
                "restore" => {
                    let p = std::path::PathBuf::from(cmd["path"].as_str().unwrap_or(""));
                    app.open_modal(crate::ui::Modal::Restore(p), cx);
                    json!({ "ok": true })
                }
                "select" => {
                    let vis = app.visible();
                    match vis.get(cmd["i"].as_u64().unwrap_or(0) as usize) {
                        Some(&i) => {
                            let id = app.vault.data.entries[i].id.clone();
                            app.select(Some(id));
                            cx.repaint();
                            json!({ "ok": true })
                        }
                        None => json!({ "error": "no such row" }),
                    }
                }
                "wheel" => {
                    let at = |k: &str| cmd[k].as_f64().unwrap_or(0.0) as f32;
                    app.event(Event::Wheel { p: pt(at("x"), at("y")), dx: 0.0, dy: at("dy"), mods: Mods::default() }, cx);
                    json!({ "ok": true })
                }
                "scroll" => {
                    app.page_scroll = cmd["y"].as_f64().unwrap_or(0.0) as f32;
                    cx.repaint();
                    json!({ "ok": true })
                }
                "clipboard_now" => {
                    if let Some(c) = &mut app.clip {
                        c.1 = std::time::Instant::now();
                    }
                    json!({ "ok": true })
                }
                "hide" => {
                    app.hidden(cx);
                    json!({ "ok": true })
                }
                "end_session" => {
                    app.event(Event::EndSession, cx);
                    json!({ "ok": true })
                }
                "lock" => {
                    app.lock("test", cx);
                    json!({ "ok": true })
                }
                "quit" => {
                    QUIT.with(|q| {
                        if let Some(q) = q.borrow().as_ref() {
                            q.set(true);
                        }
                    });
                    app.quitting = true;
                    app.update_keep();
                    cx.after(|w| w.close());
                    json!({ "ok": true })
                }
                "shot" => {
                    SHOT.with(|s| *s.borrow_mut() = cmd["file"].as_str().map(Into::into));
                    json!({ "ok": true })
                }
                "series" => {
                    let folder = std::path::PathBuf::from(cmd["folder"].as_str().unwrap_or(""));
                    SERIES.with(|s| *s.borrow_mut() = Some((folder, 0, cmd["n"].as_u64().unwrap_or(1) as u32)));
                    json!({ "ok": true })
                }
                "repaint" => {
                    cx.repaint();
                    json!({ "ok": true })
                }
                _ => json!({ "error": "unknown command" }),
            },
            None => json!({ "error": "no app" }),
        };
        let _ = tx.send(out.to_string());
        // paint now: the next command sees the window as it is (fields placed, buttons where they are drawn)
        cx.repaint();
        cx.after(|w| unsafe {
            let _ = windows::Win32::Graphics::Gdi::UpdateWindow(w.hwnd);
        });
    });
    if !sent {
        return json!({ "error": "window closed" }).to_string();
    }
    rx.recv_timeout(Duration::from_secs(30)).unwrap_or_else(|_| json!({ "error": "timeout" }).to_string())
}

fn state(app: &mut App) -> Value {
    let sel = app.selected().cloned();
    let now = crate::vault::now();
    let entries: Vec<Value> = app
        .vault
        .data
        .entries
        .iter()
        .map(|e| {
            json!({
                "id": e.id, "kind": format!("{:?}", e.kind), "title": e.title, "folder": e.folder, "favorite": e.favorite,
                "history": e.history.len(), "has_password": !e.password.is_empty(), "has_totp": !e.totp.is_empty(), "tags": e.tags.len(),
            })
        })
        .collect();
    json!({
        "screen": format!("{:?}", app.screen),
        "view": format!("{:?}", app.view),
        "busy": app.busy,
        "error": app.error,
        "unlocked": app.vault.unlocked(),
        "entries": entries,
        "visible": app.visible().len(),
        "folders": app.folders(),
        "bin": app.vault.data.bin.iter().map(|e| json!({ "id": e.id, "title": e.title })).collect::<Vec<_>>(),
        "copies": app.copies.iter().map(|(_, when, n)| json!([when, n])).collect::<Vec<_>>(),
        "offer_copy": app.offer_copy,
        "unsaved": app.vault.unsaved(),
        "rescued": app.vault.rescued(),
        "hotkey_used": crate::settings::HOTKEYS[app.hotkey_used].0,
        "pending_autotype": app.pending_autotype,
        "query": app.query,
        "selected": sel.as_ref().map(|e| json!({
            "id": e.id,
            "title": e.title,
            "code_digits": crate::totp::Totp::parse(&e.totp).map(|t| t.code_at(now).len()),
            "password_len": e.password.chars().count(),
        })),
        "form": app.form.as_ref().map(|f| json!({ "kind": format!("{:?}", f.e.kind), "new": f.new, "error": f.error, "title": f.e.title,
            "password_len": f.e.password.chars().count(), "has_totp": !f.e.totp.is_empty(), "touched": f.touched })),
        "modal": app.modal.as_ref().map(|m| format!("{m:?}")),
        "modal_error": app.modal_error,
        "restoring": app.restoring,
        "changing": app.changing,
        "locks": app.locks,
        "edit_for": app.edit_for.map(|f| format!("{f:?}")),
        "edit_shown": app.edit_shown.map(|f| format!("{f:?}")),
        "masked": app.edit_for.map(|f| app.masked(f)),
        "pick": app.pick.as_ref().map(|(t, ids)| json!({ "title": t, "n": ids.len() })),
        // where auto-type would type now (the shortcut's window, else the last one in front that was not ours)
        "type_target": app.type_target().map(|(_, t)| t),
        "shown": app.shown.iter().collect::<Vec<_>>(),
        "generated_len": app.generated.chars().count(),
        "generated_strength": crate::generator::strength(&app.generated).0.0,
        "report": app.report.as_ref().map(|(w, r)| json!({ "weak": w.len(), "reused_groups": r.len() })),
        "toast": app.toast.as_ref().map(|(t, _)| t.clone()),
        "clip_pending": app.clip.is_some(),
        "hello_on": app.hello_on,
        "hello_ok": app.hello_ok,
        // the settings rows' lines under their names: text, box drawn, height needed, the row, the control's left edge
        "subs": app.subs_drawn.iter().map(|(s, r, need, row, ctl)| json!({
            "text": s, "rect": [r.x, r.y, r.w, r.h], "need": need, "row": [row.x, row.y, row.w, row.h], "ctl_x": ctl,
        })).collect::<Vec<_>>(),
        "settings": serde_json::to_value(&app.set).unwrap_or_default(),
        "dark": app.t.dark,
        "page_h": app.page_h,
        "folder_scroll": [app.folder_scroll, app.folder_max],
        "log": app.log,
        "search_field": app.fields.iter().any(|(f, _)| *f == F::Search),
        "hwnd": app.win.hwnd.0 as isize,
        "paints": app.paints,
        // the timer of the bar under the 2FA code, in milliseconds (null: nothing glides)
        "gliding": app.gliding,
        // the settings' list of languages as drawn (System, then each language's own name), the language in use and a
        // text in it
        "menu_lang": app.menu_lang,
        "lang_list": app.hits.iter().filter_map(|(_, h)| match h {
            crate::ui::Hit::Lang(0) => Some(crate::i18n::tr("System")),
            crate::ui::Hit::Lang(i) => plume_ui::lang::ALL.get(i - 1).map(|l| l.2),
            _ => None,
        }).collect::<Vec<_>>(),
        "lang": plume_ui::lang::current().code(),
        "text": crate::i18n::tr("Settings"),
    })
}
