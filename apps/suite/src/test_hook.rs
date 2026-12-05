//! Prise d'essai : un script pilote la fenêtre sans toucher à la souris ni au clavier de l'utilisateur.
//! Elle n'existe que dans une compilation `--features test-hook`, et ne s'ouvre que si PLUME_SUITE_TEST_PORT est
//! défini. Protocole : une commande JSON par ligne sur 127.0.0.1, une réponse JSON par ligne.
//!   {"cmd":"state"}                       l'état de la fenêtre
//!   {"cmd":"click","id":"Install(1)"}     un clic sur un élément (son nom tel que `hits` le donne)
//!   {"cmd":"hits"}                        les éléments cliquables et leur rectangle
//!   {"cmd":"refresh"}                     relit ce qui est installé
//!   {"cmd":"update"}                      « Mettre à jour » (vérifie d'abord s'il le faut), sans dessin
//!   {"cmd":"key","vk":39}                 une touche
//!   {"cmd":"hover","id":"Slide"}         la souris sur un élément (sans nom : elle s'en va)
//!   {"cmd":"wheel","dy":-1}               la molette (dx : le pavé tactile)
//!   {"cmd":"drag","dx":-200}              un glissement de l'image des nouveautés (hold : sans relâcher)
//!   {"cmd":"resize","w":560,"h":560}      la taille de la fenêtre
//!   {"cmd":"close"}                       la croix de la fenêtre
//!   {"cmd":"reveal","app":9}              fait défiler la liste jusqu'à la carte de cette application
//!   {"cmd":"tab","tab":"settings","sub":2}  shows a tab (apps, today, settings) and, for Settings, one of its pages
//!   {"cmd":"page"}                        what the page that shows reports (its `state()`)
//!   {"cmd":"act","n":3}                   a click on the place `n` of the page that shows, without needing a paint
//!   {"cmd":"card","app":12}               the "more" button of an app's card (its menu opens or closes), without a paint
//!   {"cmd":"card","app":12,"line":0}      that menu opened, then its line `line` clicked

use crate::ui::{Hub, Tab, Upd};
use plume_ui::{Button, Event, Handler, Mods, Sender, Window, pt};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    sync::mpsc,
    time::Duration,
};

pub fn start(win: Window) {
    let Some(port) = std::env::var("PLUME_SUITE_TEST_PORT").ok().and_then(|p| p.parse::<u16>().ok()) else { return };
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
        let out = match h.as_any().downcast_mut::<Hub>() {
            Some(hub) => match cmd["cmd"].as_str().unwrap_or("") {
                "state" => state(hub),
                // the "Update" of the list (or of another app): checks if needed, then updates the whole suite
                "update" => {
                    hub.update_requested();
                    cx.repaint();
                    state(hub)
                }
                "refresh" => {
                    hub.refresh();
                    cx.repaint();
                    state(hub)
                }
                "tab" => {
                    let tab = match cmd["tab"].as_str().unwrap_or("") {
                        "today" => Tab::Today,
                        "settings" => Tab::Settings,
                        _ => Tab::Apps,
                    };
                    hub.show_tab(tab, cmd["sub"].as_u64().map_or(hub.sub, |n| n as usize), cx);
                    state(hub)
                }
                "page" => hub.page_now().and_then(|k| hub.pages[k].as_ref().map(|p| p.state())).unwrap_or(Value::Null),
                "act" => {
                    let n = cmd["n"].as_u64().unwrap_or(0) as u16;
                    if let Some(k) = hub.page_now() {
                        hub.with_page(k, cx, |page, hub, cx| page.act(n, hub, cx));
                    }
                    cx.repaint();
                    state(hub)
                }
                "card" => {
                    let i = cmd["app"].as_u64().unwrap_or(0) as usize;
                    if i < crate::apps::COUNT {
                        match cmd["line"].as_u64() {
                            Some(k) => {
                                hub.menu = None;
                                hub.toggle_menu(i);
                                hub.menu_act(k as usize, cx);
                            }
                            None => hub.toggle_menu(i),
                        }
                    }
                    cx.repaint();
                    state(hub)
                }
                "reveal" => {
                    let i = cmd["app"].as_u64().unwrap_or(0) as usize;
                    if i < crate::apps::COUNT {
                        hub.reveal(i);
                    }
                    cx.repaint();
                    state(hub)
                }
                "key" => {
                    hub.event(Event::Key { vk: cmd["vk"].as_u64().unwrap_or(0) as u16, mods: Mods::default(), repeat: false }, cx);
                    state(hub)
                }
                "hover" => {
                    let want = cmd["id"].as_str().unwrap_or("");
                    match hub.hits.rect_of(|id| format!("{id:?}") == want) {
                        Some(r) => hub.event(Event::MouseMove { p: pt(r.x + r.w / 2.0, r.y + 20.0), mods: Mods::default() }, cx),
                        None => hub.event(Event::MouseLeave, cx),
                    }
                    state(hub)
                }
                "wheel" => {
                    let f = |k: &str| cmd[k].as_f64().unwrap_or(0.0) as f32;
                    hub.event(Event::Wheel { p: pt(300.0, 300.0), dx: f("dx"), dy: f("dy"), mods: Mods::default() }, cx);
                    state(hub)
                }
                "drag" => {
                    let r = hub.slide_rect;
                    let (p, mods) = (pt(r.x + r.w / 2.0, r.y + r.h / 2.0 - 60.0), Mods::default());
                    let q = pt(p.x + cmd["dx"].as_f64().unwrap_or(0.0) as f32, p.y);
                    hub.event(Event::MouseDown { p, button: Button::Left, clicks: 1, mods }, cx);
                    hub.event(Event::MouseMove { p: q, mods }, cx);
                    if !cmd["hold"].as_bool().unwrap_or(false) {
                        hub.event(Event::MouseUp { p: q, button: Button::Left, mods }, cx);
                    }
                    state(hub)
                }
                "resize" => {
                    let s = hub.win.scale();
                    let px = |k: &str| (cmd[k].as_f64().unwrap_or(800.0) as f32 * s) as i32;
                    let (w, h, hwnd) = (px("w"), px("h"), hub.win.hwnd);
                    cx.after(move |_| unsafe {
                        use windows::Win32::UI::WindowsAndMessaging::{SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SetWindowPos};
                        let _ = SetWindowPos(hwnd, None, 0, 0, w, h, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
                    });
                    json!({ "ok": true })
                }
                "close" => {
                    cx.after(|w| w.close());
                    json!({ "ok": true })
                }
                "hits" => json!(hub.hits.iter().map(|(r, id)| json!({ "id": format!("{id:?}"), "rect": [r.x, r.y, r.w, r.h] })).collect::<Vec<_>>()),
                "click" => {
                    let want = cmd["id"].as_str().unwrap_or("");
                    match hub.hits.rect_of(|id| format!("{id:?}") == want) {
                        Some(r) => {
                            let p = pt(r.x + r.w / 2.0, r.y + r.h / 2.0);
                            let mods = Mods::default();
                            hub.event(Event::MouseMove { p, mods }, cx);
                            hub.event(Event::MouseDown { p, button: Button::Left, clicks: 1, mods }, cx);
                            hub.event(Event::MouseUp { p, button: Button::Left, mods }, cx);
                            json!({ "ok": true })
                        }
                        None => json!({ "error": "no such target" }),
                    }
                }
                _ => json!({ "error": "unknown command" }),
            },
            None => json!({ "error": "no app" }),
        };
        let _ = tx.send(out.to_string());
    });
    if !sent {
        return json!({ "error": "window closed" }).to_string();
    }
    rx.recv_timeout(Duration::from_secs(15)).unwrap_or_else(|_| json!({ "error": "timeout" }).to_string())
}

fn state(hub: &Hub) -> Value {
    let upd = match &hub.upd {
        Upd::Dev => json!({ "kind": "dev" }),
        Upd::Checking => json!({ "kind": "checking" }),
        Upd::UpToDate => json!({ "kind": "up-to-date" }),
        Upd::Offline => json!({ "kind": "offline" }),
        Upd::Available(v) => json!({ "kind": "available", "version": v }),
        Upd::Downloading(v, p) => json!({ "kind": "downloading", "version": v, "percent": p }),
        Upd::Installing => json!({ "kind": "installing" }),
        Upd::Done => json!({ "kind": "done" }),
        Upd::Failed(e) => json!({ "kind": "failed", "error": e }),
    };
    json!({
        "installed": hub.installed,
        "busy": hub.busy.map(|(i, install)| json!({ "app": i, "install": install })),
        "update": upd,
        "toast": hub.toast.as_ref().map(|(t, _)| t.clone()),
        "tab": format!("{:?}", hub.tab),
        "sub": hub.sub,
        "asking": hub.asking.as_ref().map(|a| json!({ "text": a.text, "ok": a.ok, "danger": a.danger, "n": a.n })),
        "hover": hub.hover.map(|id| format!("{id:?}")),
        "scroll": hub.scroll,
        "hwnd": hub.win.hwnd.0 as isize,
        "dark": hub.theme.dark,
        "version": plume_update::VERSION,
        // per app: null (not installed, or opens no files), "not-registered", "registered" or "default"
        "defaults": hub.defaults.iter().map(|d| d.map(|s| match s {
            plume_defaults::State::NotRegistered => "not-registered",
            plume_defaults::State::Registered => "registered",
            plume_defaults::State::Default => "default",
        })).collect::<Vec<_>>(),
        "explain": hub.explain,
        "confirm": hub.confirm,
        "defaulting": hub.defaulting,
        "settings_link": hub.settings_link,
        "broken": crate::apps::ALL.iter().map(|a| a.broken().is_some()).collect::<Vec<_>>(),
        "startup_on": hub.startup_on,
        // the card menu that is open (card_menu.rs): its app and lines; the last data folder it opened
        "menu": hub.menu.map(|i| json!({ "app": i, "lines": hub.menu_lines_now.iter().map(|l| format!("{l:?}")).collect::<Vec<_>>() })),
        "opened": hub.opened,
        "from_startup": hub.from_startup,
        "focused": hub.win.is_active(),
        "screen": hub.screen.as_ref().map(|s| json!({
            "version": s.version, "new": hub.screen_is_new(), "index": s.idx, "auto": s.auto, "notes_scroll": s.notes_scroll,
            "page": s.page, "page_room": s.page_room,
        })),
        "news": hub.news.as_ref().map(|n| json!({
            "version": n.version, "done": n.done, "notes": n.notes,
            "items": n.items().iter().map(|i| json!({ "title": i.title, "text": i.text, "app": i.app.map(|a| a.key()) })).collect::<Vec<_>>(),
            "pictures": n.pictures.iter().map(|p| p.as_ref().map(|p| [p.w, p.h])).collect::<Vec<_>>(),
            "apps": n.manifest.as_ref().map(|m| m.apps.iter().map(|a| a.key()).collect::<Vec<_>>()),
            "missed": n.missed.as_ref().map(|m| json!({
                "since": m.since, "more": m.more,
                "versions": m.versions.iter().map(|(v, m)| json!({ "version": v, "titles": m.items.iter().map(|i| &i.title).collect::<Vec<_>>() })).collect::<Vec<_>>(),
            })),
        })),
    })
}
