//! Prise d'essai : un script pilote la fenêtre sans toucher à la souris ni au clavier de l'utilisateur.
//! Elle n'existe que dans une compilation `--features test-hook`, et ne s'ouvre que si PLUME_SUITE_TEST_PORT est
//! défini. Protocole : une commande JSON par ligne sur 127.0.0.1, une réponse JSON par ligne.
//!   {"cmd":"state"}                       l'état de la fenêtre
//!   {"cmd":"click","id":"Install(1)"}     un clic sur un élément (son nom tel que `hits` le donne)
//!   {"cmd":"click","id":"Open(1)","right":true}  the same with the right button (the menu of an app)
//!   {"cmd":"find","text":"pdf"}           types in the search field of the Apps page ("enter": true: Enter, "esc": true: Esc)
//!   {"cmd":"hits"}                        les éléments cliquables et leur rectangle
//!   {"cmd":"refresh"}                     relit ce qui est installé
//!   {"cmd":"update"}                      « Mettre à jour » (vérifie d'abord s'il le faut), sans dessin
//!   {"cmd":"key","vk":39}                 une touche
//!   {"cmd":"hover","id":"Slide"}         la souris sur un élément (sans nom : elle s'en va)
//!   {"cmd":"wheel","dy":-1}               la molette (dx : le pavé tactile)
//!   {"cmd":"drag","dx":-200}              un glissement de l'image des nouveautés (hold : sans relâcher)
//!   {"cmd":"resize","w":560,"h":560}      la taille de la fenêtre
//!   {"cmd":"shot","file":"C:/…/a.bmp"}    a picture of the window, taken where it is drawn (nothing on the screen is
//!                                         needed); the file is there once it is whole
//!   {"cmd":"close"}                       la croix de la fenêtre
//!   {"cmd":"reveal","app":9}              fait défiler la liste jusqu'à la carte de cette application
//!   {"cmd":"tab","tab":"settings","sub":2}  shows a tab (apps, today, settings) and, for Settings, one of its pages
//!   {"cmd":"page"}                        what the page that shows reports (its `state()`)
//!   {"cmd":"act","n":3}                   a click on the place `n` of the page that shows, without needing a paint
//!   {"cmd":"card","app":12}               the "more" button of an app's card (its menu opens or closes), without a paint
//!   {"cmd":"card","app":12,"line":0}      that menu opened, then its line `line` clicked
//!   {"cmd":"welcome"}                     what the first-launch screen shows (null: it is not there)
//!   {"cmd":"welcome","n":3}               a click on its place `n` (welcome.rs), without needing a paint
//!   {"cmd":"welcome","done":true}         its "Get started"
//!   {"cmd":"report"}                      the "Report a problem" dialog: open?, its text, what its buttons did
//!   {"cmd":"report","act":"open"}         opens it (also: send, problem, idea, copy, save, discord, close), without
//!                                         needing a paint
//!   {"cmd":"report","words":"..."}        puts these words in its text field (as if typed; then `act`, if any)
//!   {"cmd":"app-update","app":4}          the Update of an app's card (versions.rs), without needing a paint
//!   {"cmd":"versions"}                    each app's versions: installed, kept installer, latest release, offers
//!   {"cmd":"outcome"}                     what the last installation did (outcome.rs); "act": "finish" or "close"
//!   {"cmd":"stale"}                       the apps still running the version before (stale.rs): list, line, last restart
//!   {"cmd":"stale","act":"check"}         reads the list again ("restart": "Restart them" without needing a paint)
//!   {"cmd":"press","id":"VideoSeek","fx":0.5}  a press and release at that part of an element's width (seek bar,
//!                                         volume); "hold": true keeps it pressed, then "move" to another part
//!   {"cmd":"move","id":"VideoSeek","fx":0.8}   the pointer to that part of an element (a drag, while it is held)
//!   {"cmd":"release"}                     lets go of the button
//!   {"cmd":"window","show":"min"}         minimizes the window without activating anything ("restore", "hide", "show")
//!   {"cmd":"video"}                       the video of the what's new screen (also in "state")
//!   {"cmd":"tools","app":4}               "Try again" / "Download" of an app's tools (tools.rs), without a paint;
//!                                         the state's "tools" says, per app, where its tools are

use crate::ui::{Hub, Tab, Upd};
use plume_ui::{Button, Canvas, Event, Handler, Mods, Sender, Window, pt};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    sync::mpsc,
    time::Duration,
};

thread_local! { static SHOT: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) }; }

/// At the end of an image: a picture of it (a plain .bmp), when one was asked.
pub fn shoot(c: &mut Canvas) {
    let Some(file) = SHOT.with(|s| s.borrow_mut().take()) else { return };
    let Some((w, h, px)) = c.picture() else { return };
    let mut b = b"BM".to_vec();
    // (the heads of the file and of the picture: 54 bytes, rows from the top, 32 bits)
    for v in [54 + px.len() as u32, 0, 54, 40, w, (h as i32).wrapping_neg() as u32, 1 | 32 << 16, 0, px.len() as u32, 0, 0, 0, 0] {
        b.extend(v.to_le_bytes());
    }
    b.extend(px);
    let tmp = file.with_extension("tmp");
    if std::fs::write(&tmp, b).is_ok() {
        let _ = std::fs::rename(&tmp, &file);
    }
}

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
                "app-update" => {
                    let i = cmd["app"].as_u64().unwrap_or(0) as usize;
                    if i < crate::apps::COUNT {
                        hub.update_app(i, cx);
                    }
                    cx.repaint();
                    state(hub)
                }
                "versions" => hub.versions_json(),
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
                "welcome" => {
                    if let Some(n) = cmd["n"].as_u64() {
                        if hub.welcome.is_some() {
                            hub.welcome_act(n as u16, cx);
                        }
                    } else if cmd["done"].as_bool() == Some(true) && hub.welcome.is_some() {
                        hub.welcome_done(cx);
                    }
                    cx.repaint();
                    hub.welcome_state()
                }
                "report" => {
                    use crate::ui::Id;
                    if let Some(words) = cmd["words"].as_str() {
                        let words = words.to_string();
                        hub.win.edit_set_text(&words);
                        hub.report_words(words, cx);
                    }
                    match cmd["act"].as_str().unwrap_or("") {
                        "open" => hub.open_report(cx),
                        "send" => hub.report_act(Id::ReportSend, cx),
                        "problem" => hub.report_act(Id::ReportProblem, cx),
                        "idea" => hub.report_act(Id::ReportIdea, cx),
                        "copy" => hub.report_act(Id::ReportCopy, cx),
                        "save" => hub.report_act(Id::ReportSave, cx),
                        "discord" => hub.report_act(Id::ReportDiscord, cx),
                        "close" => hub.report_act(Id::ReportClose, cx),
                        _ => {}
                    }
                    cx.repaint();
                    hub.report_state()
                }
                "stale" => {
                    match cmd["act"].as_str().unwrap_or("") {
                        "check" => hub.stale_check(),
                        "restart" => hub.stale_restart(cx),
                        _ => {}
                    }
                    cx.repaint();
                    stale(hub)
                }
                "outcome" => {
                    match cmd["act"].as_str().unwrap_or("") {
                        "finish" => hub.outcome_finish(cx),
                        "close" => hub.outcome_close(),
                        _ => {}
                    }
                    cx.repaint();
                    hub.outcome_json()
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
                "shot" => {
                    SHOT.with(|s| *s.borrow_mut() = cmd["file"].as_str().map(Into::into));
                    cx.repaint();
                    json!({ "ok": true })
                }
                "close" => {
                    cx.after(|w| w.close());
                    json!({ "ok": true })
                }
                "press" | "move" => {
                    let want = cmd["id"].as_str().unwrap_or("");
                    let fx = cmd["fx"].as_f64().unwrap_or(0.5).clamp(0.0, 1.0) as f32;
                    match hub.hits.rect_of(|id| format!("{id:?}") == want) {
                        Some(r) => {
                            let (p, mods) = (pt(r.x + r.w * fx, r.y + r.h / 2.0), Mods::default());
                            hub.event(Event::MouseMove { p, mods }, cx);
                            if cmd["cmd"] == "press" {
                                hub.event(Event::MouseDown { p, button: Button::Left, clicks: 1, mods }, cx);
                                if !cmd["hold"].as_bool().unwrap_or(false) {
                                    hub.event(Event::MouseUp { p, button: Button::Left, mods }, cx);
                                }
                            }
                            video(hub)
                        }
                        None => json!({ "error": "no such target" }),
                    }
                }
                "release" => {
                    hub.event(Event::MouseUp { p: pt(0.0, 0.0), button: Button::Left, mods: Mods::default() }, cx);
                    video(hub)
                }
                "window" => {
                    use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWMINNOACTIVE, SW_SHOWNA, SW_SHOWNOACTIVATE, ShowWindow};
                    // never SW_MINIMIZE: it would activate another window, maybe the one the person is using
                    let how = match cmd["show"].as_str().unwrap_or("") {
                        "min" => SW_SHOWMINNOACTIVE,
                        "restore" => SW_SHOWNOACTIVATE,
                        "hide" => SW_HIDE,
                        _ => SW_SHOWNA,
                    };
                    let hwnd = hub.win.hwnd;
                    cx.after(move |_| unsafe {
                        let _ = ShowWindow(hwnd, how);
                    });
                    json!({ "ok": true })
                }
                "video" => video(hub),
                "tools" => {
                    let i = cmd["app"].as_u64().unwrap_or(0) as usize;
                    if i < crate::apps::COUNT {
                        hub.fetch_tools(i, true, cx);
                    }
                    cx.repaint();
                    state(hub)
                }
                "find" => {
                    if let Some(q) = cmd["text"].as_str() {
                        hub.find_start(None);
                        hub.query = q.to_string();
                        hub.scroll = 0.0;
                        hub.win.edit_set_text(q);
                    }
                    for (key, vk) in [("enter", 0x0D), ("esc", 0x1B)] {
                        if cmd[key].as_bool() == Some(true) {
                            hub.event(Event::EditKey { vk, mods: Mods::default() }, cx);
                        }
                    }
                    cx.repaint();
                    state(hub)
                }
                "hits" => json!(hub.hits.iter().map(|(r, id)| json!({ "id": format!("{id:?}"), "rect": [r.x, r.y, r.w, r.h] })).collect::<Vec<_>>()),
                "click" => {
                    let want = cmd["id"].as_str().unwrap_or("");
                    match hub.hits.rect_of(|id| format!("{id:?}") == want) {
                        Some(r) => {
                            let p = pt(r.x + r.w / 2.0, r.y + r.h / 2.0);
                            let mods = Mods::default();
                            let button = if cmd["right"].as_bool() == Some(true) { Button::Right } else { Button::Left };
                            hub.event(Event::MouseMove { p, mods }, cx);
                            hub.event(Event::MouseDown { p, button, clicks: 1, mods }, cx);
                            hub.event(Event::MouseUp { p, button, mods }, cx);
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
    let mut v = json!({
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
        "version": plume_update::SUITE_VERSION,
        // what this program's own version information says (read in memory: what an app shows as its version)
        "own_version": plume_update::VERSION.as_str(),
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
    });
    // the apps waiting for their install, those just installed (still shown where Install was), the search
    v["queue"] = json!(hub.queue);
    v["fresh"] = json!((0..crate::apps::COUNT).filter(|&i| hub.fresh[i]).collect::<Vec<_>>());
    v["query"] = json!(hub.query);
    v["retired_open"] = json!(hub.retired_open);
    // the first-launch screen and the report dialog are open
    v["welcome"] = Value::from(hub.welcome.is_some());
    v["report"] = Value::from(hub.report.is_some());
    v["stale"] = stale(hub);
    v["tools"] = crate::tools::report(&hub.fetches);
    v["versions"] = hub.versions_json();
    v["video"] = video(hub);
    if let Some(n) = &hub.news {
        v["news"]["video"] = n.video().map_or(Value::Null, |m| json!({ "file": m.file, "title": m.title, "text": m.text }));
        v["news"]["poster"] = n.poster.as_ref().map_or(Value::Null, |p| json!([p.w, p.h]));
    }
    v
}

/// The video of the what's new screen: where it is (poster, downloading, opening, playing, paused, ended,
/// failed-download, failed-refused), what its slide says, its time, its sound (as chosen, and as the engine plays it:
/// silent in tests), its view, and the frames drawn so far.
fn video(hub: &Hub) -> Value {
    use crate::video_slide::Stage;
    let Some(v) = &hub.video else {
        return json!({ "stage": "poster", "on_slide": hub.on_video_slide(), "message": hub.has_video().then(|| hub.video_message()).flatten(),
                       "muted": hub.video_sound.1, "volume": hub.video_sound.0, "large": false, "frames": 0, "position": null });
    };
    let p = v.player.as_ref();
    let stage = match v.stage {
        Stage::Poster => "poster",
        Stage::Downloading(..) => "downloading",
        Stage::Opening => "opening",
        Stage::Ready if p.is_some_and(|p| p.ended()) => "ended",
        Stage::Ready if p.is_some_and(|p| p.paused()) => "paused",
        Stage::Ready => "playing",
        Stage::Failed(crate::news::VideoError::Refused) => "failed-refused",
        Stage::Failed(_) => "failed-download",
    };
    let (got, total) = match v.stage {
        Stage::Downloading(g, t) => (Some(g), t),
        _ => (None, None),
    };
    json!({
        "stage": stage,
        "on_slide": hub.on_video_slide(),
        "message": hub.video_message(),
        "got": got, "total": total,
        "position": p.map(|p| p.position()), "duration": p.map(|p| p.duration()),
        "size": p.map(|p| p.size()).map(|(w, h)| [w, h]),
        "muted": hub.video_sound.1, "volume": hub.video_sound.0,
        "engine_volume": p.map(|p| p.sound().0), "engine_muted": p.map(|p| p.sound().1),
        "large": v.large, "frames": v.frames, "controls": v.controls(),
    })
}

/// The apps still running the version before: each process, the words of the line, the last restart.
fn stale(hub: &Hub) -> Value {
    use crate::stale;
    let st = &hub.stale;
    let (still, by_hand) = st.groups();
    let tr = crate::pages::tr;
    json!({
        "enabled": stale::enabled(),
        "busy": st.busy,
        "tried": st.tried,
        "list": st.list.iter().map(|p| json!({ "pid": p.pid, "app": p.app.key(), "exe": p.exe.display().to_string(), "windowed": p.windowed })).collect::<Vec<_>>(),
        "still": still.iter().map(|a| a.key()).collect::<Vec<_>>(),
        "by_hand": by_hand.iter().map(|a| a.key()).collect::<Vec<_>>(),
        "line": (!still.is_empty()).then(|| stale::still_line(&still, tr)),
        "hand_line": (!by_hand.is_empty()).then(|| stale::by_hand_line(&by_hand, tr)),
        "button": (!still.is_empty()).then(|| stale::button_label(still.len(), st.busy, tr)),
        "last": st.last.iter().map(|d| json!({ "pid": d.pid, "app": d.app.key(), "outcome": format!("{:?}", d.outcome), "started": d.started })).collect::<Vec<_>>(),
    })
}
