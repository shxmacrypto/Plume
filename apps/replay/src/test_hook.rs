//! Test socket: a script drives Plume Replay without the user's mouse, keyboard or screen. Only in a `--features
//! test-hook` build, and only when PLUME_REPLAY_TEST_PORT is set. One JSON command per line on 127.0.0.1, one answer.
//!   {"cmd":"state"}                              the page, the settings, the capture, the clips, the last words said
//!   {"cmd":"hits"}                               the controls of the window: name and place
//!   {"cmd":"click","id":"Clips"}                 a click on one of them ("right":true, "twice":true, "ctrl", "shift")
//!   {"cmd":"mouse","do":"down|move|up","x":0,"y":0}   the pointer in the window (its units, from its top left)
//!   {"cmd":"key","vk":46,"ctrl":true}            a key of the window; {"cmd":"type","text":"…"} types in its text field,
//!                                                {"cmd":"editkey","vk":13} is a key of that field
//!   {"cmd":"wheel","dy":-3}                      over the middle of the page (or "x", "y")
//!   {"cmd":"set","key":"length","value":30}      a setting, as if it was changed in its page
//!   {"cmd":"go","to":"Clips|Settings|First","id":3}   a page ("id": that clip)
//!   {"cmd":"ask","args":["--save"]}              what a second launch asks
//!   {"cmd":"seen","what":"game|unknown|away|hidden|gone","name":"…","exe":"…","pid":1,"w":1920,"h":1080,"fps":60}   what the
//!                                                watch would tell; the game is made up here (no hwnd: nothing of the screen)
//!   {"cmd":"tell","what":"still|black|right"}    what the capture would tell of the game's picture
//!   {"cmd":"press"}                              the key that saves
//!   {"cmd":"menu"}, {"cmd":"tray","n":1}         the menu of the icon near the clock, a line of it
//!   {"cmd":"clip","do":"copy|drag|bin|show|open|cut|star|unstar|rename|look","ids":[3],"title":"…"}   done with clips
//!   {"cmd":"size","w":1080,"h":740}              another size of the window
//!   {"cmd":"shot","file":"C:/…/a.png"}           a picture of the window, taken where it is drawn (the file is there
//!                                                once it is whole)

use crate::{
    engine::{Tell, Trouble, sound::Mic},
    games::{Game, Seen},
    ops,
    settings::Settings,
    ui::{App, Do, Part, Where},
};
use plume_ui::{Button, Canvas, Cx, Event, Handler, Mods, Sender, Window, pt};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    path::PathBuf,
    sync::mpsc,
    time::Duration,
};

thread_local! { static SHOT: RefCell<Option<PathBuf>> = const { RefCell::new(None) }; }

pub fn start(win: Window) {
    let Some(port) = std::env::var("PLUME_REPLAY_TEST_PORT").ok().and_then(|p| p.parse::<u16>().ok()) else { return };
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

/// Made-up microphones and programs, in place of those of the PC (PLUME_REPLAY_FAKE_AUDIO).
pub fn lists() -> Option<(Vec<Mic>, Vec<Game>)> {
    std::env::var_os("PLUME_REPLAY_FAKE_AUDIO")?;
    let mic = |id: &str, name: &str, usual, bluetooth| Mic { id: id.into(), name: name.into(), usual, bluetooth };
    let mics = vec![mic("a", "Microphone (USB Audio)", true, false), mic("b", "Headset (Hands-Free)", false, true)];
    let names = ["Asteroid Miner", "Castle Siege II", "Drift Legends", "Forest Keeper", "Harbour Tales", "Night Racer", "Space Traders Online"];
    let game = |n: &&str| Game { exe: format!("{}.exe", n.to_lowercase().replace(' ', "")), name: n.to_string(), ..Default::default() };
    Some((mics, names.iter().map(game).collect()))
}

fn command(app: &mut App, cmd: &Value, cx: &mut Cx) -> Value {
    let num = |k: &str, d: f64| cmd[k].as_f64().unwrap_or(d) as f32;
    let words = |k: &str| cmd[k].as_str().unwrap_or("").to_string();
    match cmd["cmd"].as_str().unwrap_or("") {
        "state" => state(app),
        "hits" => json!(app.targets().iter().map(|(id, r)| json!({ "id": id, "rect": [r.x, r.y, r.w, r.h] })).collect::<Vec<_>>()),
        "click" => {
            let want = words("id");
            let Some((_, r)) = app.targets().into_iter().rfind(|t| t.0 == want) else { return json!({ "error": "no such target" }) };
            let p = pt(r.x + r.w / 2.0, r.y + r.h / 2.0);
            let button = if cmd["right"].as_bool().unwrap_or(false) { Button::Right } else { Button::Left };
            let mods = mods(cmd);
            app.event(Event::MouseMove { p, mods }, cx);
            app.event(Event::MouseDown { p, button, clicks: 1, mods }, cx);
            app.event(Event::MouseUp { p, button, mods }, cx);
            if cmd["twice"].as_bool().unwrap_or(false) {
                app.event(Event::MouseDown { p, button, clicks: 2, mods }, cx);
                app.event(Event::MouseUp { p, button, mods }, cx);
            }
            ok()
        }
        "mouse" => {
            let (p, mods) = (pt(num("x", 0.0), num("y", 0.0)), mods(cmd));
            app.event(
                match cmd["do"].as_str().unwrap_or("move") {
                    "down" => Event::MouseDown { p, button: Button::Left, clicks: 1, mods },
                    "up" => Event::MouseUp { p, button: Button::Left, mods },
                    _ => Event::MouseMove { p, mods },
                },
                cx,
            );
            ok()
        }
        "wheel" => {
            app.event(Event::Wheel { p: pt(num("x", 600.0), num("y", 400.0)), dx: 0.0, dy: num("dy", -1.0), mods: mods(cmd) }, cx);
            ok()
        }
        "key" => {
            app.event(Event::Key { vk: cmd["vk"].as_u64().unwrap_or(0) as u16, mods: mods(cmd), repeat: false }, cx);
            ok()
        }
        "type" => {
            let text = words("text");
            if !app.core.win.edit_visible() {
                return json!({ "error": "no text field" });
            }
            app.core.win.edit_set_text(&text);
            app.event(Event::EditChanged(text), cx);
            ok()
        }
        "editkey" => {
            app.event(Event::EditKey { vk: cmd["vk"].as_u64().unwrap_or(13) as u16, mods: mods(cmd) }, cx);
            ok()
        }
        "set" => {
            let key = words("key");
            let mut s = serde_json::to_value(&app.core.set).unwrap_or_default();
            s[&key] = cmd["value"].clone();
            match serde_json::from_value::<Settings>(s) {
                Ok(new) => {
                    app.core.set = new;
                    app.core.ask(Do::Changed(match key.as_str() {
                        "length" => Part::Length,
                        "key_save" => Part::Key,
                        "folder" => Part::Folder,
                        "theme" | "lang" => Part::Look,
                        _ => Part::Capture,
                    }));
                    app.event(Event::Timer(0), cx);
                    ok()
                }
                Err(e) => json!({ "error": e.to_string() }),
            }
        }
        "go" => {
            let to = match (cmd["to"].as_str().unwrap_or(""), cmd["id"].as_u64()) {
                (_, Some(id)) => Where::Clip(id),
                ("Settings", _) => Where::Settings,
                ("First", _) => Where::First,
                _ => Where::Clips,
            };
            app.go(to, cx);
            ok()
        }
        "ask" => {
            let args: Vec<String> = cmd["args"].as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect()).unwrap_or_default();
            app.asked(&args, cx);
            app.event(Event::Timer(0), cx);
            ok()
        }
        "seen" => {
            let g = Game { hwnd: 0, pid: num("pid", 1.0) as u32, exe: words("exe"), name: words("name") };
            app.flow.fake = Some((num("w", 1920.0) as u32, num("h", 1080.0) as u32, num("fps", 60.0) as u32));
            app.play(match cmd["what"].as_str().unwrap_or("") {
                "game" => Seen::Game(g),
                "unknown" => Seen::Unknown(g),
                "away" => Seen::Away(false),
                "hidden" => Seen::Away(true),
                _ => Seen::Gone,
            });
            app.tick(cx);
            ok()
        }
        "tell" => {
            app.capture_says(match cmd["what"].as_str().unwrap_or("") {
                "right" => Tell::Right,
                "black" => Tell::Wrong(Trouble::Black, false),
                _ => Tell::Wrong(Trouble::NoPicture, false),
            });
            ok()
        }
        "press" => {
            app.key(crate::engine::clock::now());
            ok()
        }
        "menu" => json!(app.tray_menu().iter().map(|l| json!({ "id": l.id, "label": l.label, "ticked": l.ticked, "off": l.off })).collect::<Vec<_>>()),
        "tray" => {
            app.tray_chosen(cmd["n"].as_u64().unwrap_or(0) as u32, cx);
            app.event(Event::Timer(0), cx);
            ok()
        }
        "clip" => {
            let ids: Vec<u64> = cmd["ids"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
            let (core, id) = (&mut app.core, ids.first().copied().unwrap_or(0));
            let mut said = ok();
            match cmd["do"].as_str().unwrap_or("") {
                "copy" => ops::copy(core, &ids),
                "drag" => ops::drag(core, &ids, cx),
                "bin" => ops::bin(core, &ids),
                "show" => ops::reveal(core, id),
                "open" => ops::open_outside(core, id),
                "cut" => ops::open_in_cut(core, id),
                "star" => ids.iter().for_each(|id| core.library.star(*id, true)),
                "unstar" => ids.iter().for_each(|id| core.library.star(*id, false)),
                "rename" => said = json!({ "refused": core.library.rename(id, &words("title")).err().map(|e| format!("{e:?}")) }),
                _ => core.library.look(),
            }
            app.event(Event::Timer(0), cx);
            said
        }
        "size" => {
            use windows::Win32::UI::WindowsAndMessaging::{SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SetWindowPos};
            let (w, h) = ((num("w", 1080.0) * cx.scale) as i32, (num("h", 740.0) * cx.scale) as i32);
            cx.after(move |win| unsafe {
                let _ = SetWindowPos(win.hwnd, None, 0, 0, w, h, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
            });
            ok()
        }
        "shot" => {
            SHOT.with(|s| *s.borrow_mut() = Some(PathBuf::from(words("file"))));
            cx.repaint();
            ok()
        }
        c => json!({ "error": format!("unknown command {c}") }),
    }
}

fn state(app: &mut App) -> Value {
    json!({
        "page": format!("{:?}", app.at),
        "seen": crate::sys::seen(app.core.win.hwnd),
        "set": serde_json::to_value(&app.core.set).unwrap_or_default(),
        "live": app.flow_state(),
        "clips": app.core.library.clips().iter().map(|c| json!({ "id": c.id, "path": c.path, "title": c.title, "game": c.game, "secs": c.secs, "size": c.size, "w": c.w, "h": c.h, "star": c.star, "when": c.when.code() })).collect::<Vec<_>>(),
        "library": { "ready": app.core.library.ready(), "lost": app.core.library.lost(), "version": app.core.library.version(), "games": app.core.library.games() },
        "copied": ops::copied(),
        "asked": ops::asked(),
        "making": app.core.making.as_ref().map(|m| m.work.progress()),
        "words": app.core.last_words(),
        "toast": crate::toast::told().map(|((kind, title, words), at)| json!({ "kind": format!("{kind:?}"), "title": title, "words": words, "at": at.map(|a| a.0), "seen": at.map(|a| a.1) })),
        "chimes": crate::chime::heard(),
        "field": app.core.win.edit_visible(),
        "this": app.describe(),
    })
}

/// At the end of an image: a picture of it, when one was asked.
pub fn shoot(c: &mut Canvas) {
    let Some(file) = SHOT.with(|s| s.borrow_mut().take()) else { return };
    let Some((w, h, px)) = c.picture() else { return };
    if let Some(png) = crate::pix::encode(&crate::pix::Pix { w, h, px }, None) {
        let tmp = file.with_extension("tmp");
        if std::fs::write(&tmp, png).is_ok() {
            let _ = std::fs::rename(&tmp, &file);
        }
    }
}

/// This program runs on a desktop that nobody sees.
pub fn unseen() -> bool {
    use std::ffi::c_void;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetThreadDesktop(thread: u32) -> *mut c_void;
        fn GetUserObjectInformationW(object: *mut c_void, what: i32, to: *mut c_void, size: u32, needed: *mut u32) -> i32;
    }
    let mut name = [0u16; 64];
    // SAFETY: the signatures Windows documents; 2 is UOI_NAME, and the size is that of `name`
    let ok = unsafe {
        let d = GetThreadDesktop(windows::Win32::System::Threading::GetCurrentThreadId());
        GetUserObjectInformationW(d, 2, name.as_mut_ptr() as _, size_of_val(&name) as u32, std::ptr::null_mut())
    };
    let end = name.iter().position(|c| *c == 0).unwrap_or(name.len());
    ok != 0 && !String::from_utf16_lossy(&name[..end]).eq_ignore_ascii_case("Default")
}
