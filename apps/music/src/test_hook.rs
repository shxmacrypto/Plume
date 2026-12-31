//! Test socket: a script drives the window without the user's mouse or keyboard. Only in a `--features test-hook`
//! build, and only when PLUME_MUSIC_TEST_PORT is set. One JSON command per line on 127.0.0.1, one answer per line.
//!   {"cmd":"state"}                        the window's state
//!   {"cmd":"hits"}                         clickable elements and their rectangles
//!   {"cmd":"laid"}                         texts laid out in the last image, their boxes and measured sizes
//!   {"cmd":"click","id":"Nav(Songs)"}      a click on an element (its name as `hits` gives it)
//!   {"cmd":"rclick","id":"Row(0)"}         a right click
//!   {"cmd":"type","text":"…"}              text in the open field (search, dialog)
//!   {"cmd":"key","vk":13}                  a key, given to the field when it is open
//!   {"cmd":"set","key":"background","value":"blur"}   a setting
//!   {"cmd":"import","link":"https://…"}    imports a link
//!   {"cmd":"search","q":"…"}               searches
//!   {"cmd":"play_result","i":0}            plays the n-th row of the page
//!   {"cmd":"mouse","do":"down","x":1,"y":1}  a mouse event (down, move, up), with ctrl and shift
//!   {"cmd":"pick","rows":[1,2]}            selects rows of the page
//!   {"cmd":"order","id":"…"}               the songs of a playlist, the queue and where it is
//!   {"cmd":"spectrum"}                     what the visualizer hears
//!   {"cmd":"now_at","p":0.5}               holds "Now playing" in the middle of its opening
//!   {"cmd":"frames"}                       the images of the last movement
//!   {"cmd":"jam"}                          the Jam, and how far the sound is from where it should be
//!   {"cmd":"phone","do":"pair"}            Settings > Phone (ui/phone.rs): on, off, pair, close, yes, no, remove
//!   {"cmd":"open","text":"…"}              what the command line or a link gives
//!   {"cmd":"track","key":"…"}             what the library knows of a song (without a key: every song)
//!   {"cmd":"others"}                       the lyrics to choose from (never their words)
//!   {"cmd":"wheel","x":1,"y":1,"dy":-3}    the mouse wheel (the page scrolls smoothly)
//!   {"cmd":"scroll_frames"}                the images drawn while the page scrolled (then forgotten)
//!   {"cmd":"latin"}                        the lyrics' readings in Latin letters (offered, on, lines, drawn)
//!   {"cmd":"homemix","shift":86400}   the home's mixes (the clock moved by a test)
//!   {"cmd":"community","refresh":true}  the community playlists and the share dialog
//!   {"cmd":"xf","log":true,"clear":true}   a crossfade on screen: the mix heard and drawn, events, each image's numbers
//!   {"cmd":"outputs","set":"id|name|bt|on;…","default":"id","bt":"ok"}   "Play on": pretended outputs changed (a test
//!                                          started with PLUME_MUSIC_FAKE_OUTPUTS), what the engine plays to
//!   {"cmd":"ma"}                           artists' pages (fetches, lists), the queue's list (scroll, pick), the radio of a search
//!   {"cmd":"media","button":"pause"}       a button of Windows' media controls (play, pause, next, previous)

use crate::ui::{App, View};
use plume_ui::{Button, Event, Handler, Mods, Sender, Window, pt};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    sync::mpsc,
    time::Duration,
};

pub fn start(win: Window) {
    let Some(port) = std::env::var("PLUME_MUSIC_TEST_PORT").ok().and_then(|p| p.parse::<u16>().ok()) else { return };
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

fn mods(cmd: &Value) -> Mods {
    let on = |k: &str| cmd[k].as_bool().unwrap_or(false);
    Mods { ctrl: on("ctrl"), shift: on("shift"), alt: on("alt") }
}

/// The images of the last movement: how long between two of them, and to draw one, in milliseconds.
fn frames(app: &mut App) -> Value {
    let stat = |mut v: Vec<f32>| {
        v.sort_by(f32::total_cmp);
        let ms = |x: f32| (x * 100_000.0).round() / 100.0;
        if v.is_empty() { json!(null) } else { json!({ "median": ms(v[v.len() / 2]), "worst": ms(v[v.len() - 1]), "n": v.len() }) }
    };
    // the first one waited for the click
    let between: Vec<f32> = app.frames.iter().skip(1).map(|f| f.0).collect();
    json!({ "between": stat(between), "all": app.frames.iter().map(|f| ((f.0 * 10_000.0).round() / 10.0, (f.1 * 10_000.0).round() / 10.0)).collect::<Vec<_>>(), "draw": stat(app.frames.iter().map(|f| f.1).collect()), "p": app.now_p.x, "side": app.side_p.x, "moving": app.now_moving(), "arts": app.arts.len() })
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

/// The mini player, driven with the events its window would get.
fn mini(app: &mut App, cmd: &Value, cx: &mut plume_ui::Cx) -> Value {
    use crate::ui::mini::Mini;
    if let Some(on) = cmd["on"].as_bool()
        && on != app.mini_on()
    {
        app.mini_toggle(cx);
        return json!({ "ok": true });
    }
    let Some(win) = app.mini else { return json!({ "open": false, "form": app.set.mini_form, "at": app.set.mini_at, "w": app.set.mini_w }) };
    if let Some(v) = cmd["size"].as_array() {
        use windows::Win32::{
            Foundation::{LPARAM, RECT, WPARAM},
            UI::WindowsAndMessaging::{SendMessageW, WM_EXITSIZEMOVE, WM_SIZING},
        };
        let s = win.scale() as f64;
        let n = |i: usize| (v.get(i).and_then(|x| x.as_f64()).unwrap_or(0.0) * s) as i32;
        let mut r = RECT { left: 0, top: 0, right: n(0), bottom: n(1) };
        unsafe {
            SendMessageW(win.hwnd, WM_SIZING, Some(WPARAM(8)), Some(LPARAM(&mut r as *mut RECT as isize)));
            SendMessageW(win.hwnd, WM_EXITSIZEMOVE, None, None);
        }
        return json!({ "ok": true });
    }
    let cmd = cmd.clone();
    let state = win.with(move |h, cx| {
        let mods_ = mods(&cmd);
        let at = match (cmd["click"].as_str(), cmd["x"].as_f64(), cmd["y"].as_f64()) {
            (Some(name), ..) => h.as_any().downcast_mut::<Mini>().and_then(|m| m.target(name)).map(|r| {
                let f = cmd["f"].as_f64().unwrap_or(0.5) as f32;
                pt(r.x + r.w * f, r.y + r.h / 2.0)
            }),
            (None, Some(x), Some(y)) => Some(pt(x as f32, y as f32)),
            _ => None,
        };
        if let Some(p) = at {
            h.event(Event::MouseMove { p, mods: mods_ }, cx);
            if cmd["click"].is_string() {
                h.event(Event::MouseDown { p, button: Button::Left, clicks: 1, mods: mods_ }, cx);
                h.event(Event::MouseUp { p, button: Button::Left, mods: mods_ }, cx);
            }
        }
        if cmd["leave"].as_bool() == Some(true) {
            h.event(Event::MouseLeave, cx);
        }
        if let Some(vk) = cmd["key"].as_u64() {
            h.event(Event::Key { vk: vk as u16, mods: mods_, repeat: false }, cx);
        }
        let hwnd = cx.window.hwnd;
        let m = h.as_any().downcast_mut::<Mini>()?;
        if let Some(path) = cmd["save"].as_str() {
            m.shoot = Some((path.into(), None));
            cx.repaint();
        }
        Some(m.state(hwnd))
    });
    state.flatten().unwrap_or_default()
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
                    let text = cmd["text"].as_str().unwrap_or("").to_string();
                    app.win.edit_set_text(&text);
                    app.event(Event::EditChanged(text), cx);
                    json!({ "ok": true })
                }
                "key" => {
                    let vk = cmd["vk"].as_u64().unwrap_or(0) as u16;
                    if app.win.edit_visible() && matches!(vk, 0x09 | 0x0D | 0x1B) {
                        app.event(Event::EditKey { vk, mods: Mods::default() }, cx);
                    } else {
                        app.event(
                            Event::Key {
                                vk,
                                mods: mods(&cmd),
                                repeat: false,
                            },
                            cx,
                        );
                    }
                    json!({ "ok": true })
                }
                "set" => {
                    let k = cmd["key"].as_str().unwrap_or("");
                    let v = &cmd["value"];
                    let mut s = serde_json::to_value(&app.set).unwrap_or_default();
                    s[k] = v.clone();
                    match serde_json::from_value::<crate::settings::Settings>(s) {
                        Ok(mut new) => {
                            // (Music's own glass switch: set as the person sets it, their choice from then on)
                            if k == "glass" {
                                new.choose_glass(v.as_bool().unwrap_or(false));
                            }
                            // (in memory only, never in the JSON of the settings)
                            new.deepl_key = if k == "deepl_key" { v.as_str().unwrap_or("").into() } else { app.set.deepl_key.clone() };
                            app.set = new;
                            app.gif = None;
                            app.gif_failed = false;
                            app.settings_changed(cx);
                            json!({ "ok": true })
                        }
                        Err(e) => json!({ "error": e.to_string() }),
                    }
                }
                // what the library knows of a song: {"key": "…"}, or of all of them
                "track" => match cmd["key"].as_str() {
                    Some(k) => serde_json::to_value(app.lib.tracks.get(k)).unwrap_or_default(),
                    None => json!(app.lib.tracks.values().map(|t| json!([t.key, t.title, t.artist, t.path])).collect::<Vec<_>>()),
                },
                "go" => {
                    let v = match cmd["view"].as_str().unwrap_or("") {
                        "home" => View::Home,
                        "search" => View::Search,
                        "songs" => View::Songs,
                        "albums" => View::Albums,
                        "artists" => View::Artists,
                        "liked" => View::Liked,
                        "downloads" => View::Downloads,
                        "settings" => View::Settings,
                        "recap" => View::Recap,
                        "accounts" => View::Accounts,
                        "account" => View::Account,
                        p if p.starts_with("artist:") => View::Artist(p["artist:".len()..].to_string()),
                        p if p.starts_with("release:") => View::Release(p["release:".len()..].to_string()),
                        p if p.starts_with("made:") => View::Made(p[5..].to_string()),
                        p => View::Playlist(p.trim_start_matches("playlist:").to_string()),
                    };
                    app.go(v, cx);
                    json!({ "ok": true })
                }
                "now" => {
                    app.show_now(cmd["open"].as_bool().unwrap_or(true));
                    app.kick(cx);
                    cx.repaint();
                    json!({ "ok": true })
                }
                "now_at" => {
                    app.show_now(cmd["open"].as_bool().unwrap_or(true));
                    app.now_p.jump(cmd["p"].as_f64().unwrap_or(0.5) as f32);
                    app.now_p.held = true;
                    cx.repaint();
                    json!({ "ok": true })
                }
                "frames" => frames(app),
                "mouse" => {
                    let p = pt(cmd["x"].as_f64().unwrap_or(0.0) as f32, cmd["y"].as_f64().unwrap_or(0.0) as f32);
                    let m = mods(&cmd);
                    app.event(
                        match cmd["do"].as_str() {
                            Some("down") => Event::MouseDown { p, button: Button::Left, clicks: 1, mods: m },
                            Some("up") => Event::MouseUp { p, button: Button::Left, mods: m },
                            _ => Event::MouseMove { p, mods: m },
                        },
                        cx,
                    );
                    cx.repaint();
                    json!({ "ok": true })
                }
                "pick" => {
                    app.picked = cmd["rows"].as_array().into_iter().flatten().filter_map(|r| r.as_u64().map(|r| r as usize)).collect();
                    app.sel = app.picked.first().copied();
                    cx.repaint();
                    json!({ "ok": true })
                }
                "order" => {
                    let id = cmd["id"].as_str().unwrap_or("");
                    json!({
                        "tracks": app.lib.playlist(id).map(|p| p.tracks.clone()),
                        "queue": app.queue,
                        "qpos": app.qpos,
                        "from": app.queue_from,
                        "picked": app.picked.iter().collect::<Vec<_>>(),
                        "rows": app.row_tops,
                        "drop": match &app.drag { Some(crate::ui::Drag::Rows(_, p)) => app.drop_at(*p), _ => None },
                        "dragging": app.drag.is_some(),
                    })
                }
                "playlist" => {
                    // invented songs: {"name":…, "source":…, "tracks":[{…}]}
                    let id = app.lib.new_playlist(cmd["name"].as_str().unwrap_or("Test"));
                    let keys: Vec<String> = cmd["tracks"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|t| serde_json::from_value::<crate::library::Track>(t.clone()).ok())
                        .map(|t| app.lib.upsert(t))
                        .collect();
                    if let Some(p) = app.lib.playlist_mut(&id) {
                        p.tracks = keys;
                        p.source = cmd["source"].as_str().map(String::from);
                    }
                    app.lib.save();
                    app.rows_for = None;
                    cx.repaint();
                    json!({ "id": id })
                }
                "jam" => crate::ui::jam::state(app),
                "phone" => crate::ui::phone::hook(app, &cmd, cx),
                // artists' pages, the queue's order, the radio after a search
                "ma" => app.ma_state(),
                "outputs" => outputs(app, &cmd),
                "foryou" => crate::ui::foryou::state(app),
                // the home's mixes ({"shift": seconds on the clock}, {"check": true}) and the community playlists
                "homemix" => crate::ui::homemix::hook(app, &cmd),
                "community" => crate::ui::community::hook(app, &cmd),
                // the listening history and the Recap: {"period": "month"}, {"reload": true}, {"card": "<path>.png"}
                "recap" => crate::ui::recap::hook(app, &cmd, cx),
                // the accounts (no sign-in, no token): {"drop": ["<path>"]} brings files as if dropped on the window
                "accounts" => crate::ui::accounts::hook(app, &cmd, cx),
                // the Plume account (never a token): {"do": "google"}, {"do": "sync"}…
                "account" => crate::ui::account::hook(app, &cmd, cx),
                "open" => {
                    app.open_args(cmd["text"].as_str().unwrap_or(""), cx);
                    json!({ "ok": true })
                }
                "spectrum" => {
                    let f = app.viz.frame();
                    json!({
                        "bands": f.bands.to_vec(), "level": f.level, "bass": f.bass, "beat": f.beat, "peak_hz": f.peak_hz, "seq": f.seq,
                        "still": f.still(), "fps": app.viz.fps(), "busy_us": app.viz.busy_us(), "paints": app.paints, "anim": app.anim_on,
                        "energy": app.motion_viz.energy, "phase": app.motion_viz.phase, "band_1k": crate::viz::band_of(1000.0),
                        "underruns": app.st.underruns, "hidden": app.hidden, "covers": app.covers.size(), "arts": app.arts.len(),
                    })
                }
                "cover_check" => {
                    app.cover_check = cmd["on"].as_bool().unwrap_or(false);
                    json!({ "ok": true })
                }
                "win_reduce" => {
                    app.win_reduce = cmd["on"].as_bool().unwrap_or(true);
                    cx.repaint();
                    json!({ "ok": true })
                }
                "others" => json!(app.others.as_ref().map(|o| json!({
                    "done": o.done,
                    "list": o.list.iter().map(|f| json!({ "source": f.source, "title": f.title, "artist": f.artist, "dur": f.dur, "synced": f.synced, "fit": format!("{:?}", f.fit) })).collect::<Vec<_>>(),
                }))),
                "menu" => json!(app.menu.as_ref().map(|m| m.items.iter().map(|i| i.0.clone()).collect::<Vec<_>>())),
                // the texts laid out in the last image (long languages): what, text, box, measured width (or height)
                "laid" => json!(app.laid.iter().map(|(w, t, r, m)| json!({ "what": w, "text": t, "box": [r.x, r.y, r.w, r.h], "m": m })).collect::<Vec<_>>()),
                "search" => {
                    app.query = cmd["q"].as_str().unwrap_or("").to_string();
                    app.go(View::Search, cx);
                    app.local_results = app.lib.search(&app.query);
                    app.run_search(cx);
                    json!({ "ok": true })
                }
                "import" => {
                    app.open_import(Some(cmd["link"].as_str().unwrap_or("").to_string()), cx);
                    json!({ "ok": true })
                }
                "play_result" => {
                    let i = cmd["i"].as_u64().unwrap_or(0) as usize;
                    app.play_rows(i, cx);
                    json!({ "ok": true })
                }
                "seek" => {
                    app.seek_to(cmd["t"].as_f64().unwrap_or(0.0));
                    json!({ "ok": true })
                }
                "scroll" => {
                    app.scroll_to = cmd["y"].as_f64().unwrap_or(0.0) as f32;
                    app.scroll = app.scroll_to;
                    cx.repaint();
                    json!({ "ok": true })
                }
                "wheel" => {
                    let p = pt(cmd["x"].as_f64().unwrap_or(0.0) as f32, cmd["y"].as_f64().unwrap_or(0.0) as f32);
                    app.event(Event::Wheel { p, dx: 0.0, dy: cmd["dy"].as_f64().unwrap_or(-1.0) as f32, mods: mods(&cmd) }, cx);
                    json!({ "ok": true })
                }
                "scroll_frames" => {
                    let f = std::mem::take(&mut app.scroll_frames);
                    let mut between: Vec<f32> = f.iter().skip(1).map(|x| x.0 * 1000.0).collect();
                    let mut draw: Vec<f32> = f.iter().map(|x| x.1 * 1000.0).collect();
                    between.sort_by(f32::total_cmp);
                    draw.sort_by(f32::total_cmp);
                    let at = |v: &Vec<f32>, q: f32| v.get(((v.len() as f32 - 1.0) * q) as usize).copied().unwrap_or(0.0);
                    json!({ "n": f.len(), "between_median": at(&between, 0.5), "between_worst": at(&between, 1.0), "draw_median": at(&draw, 0.5), "draw_worst": at(&draw, 1.0) })
                }
                // the mini player: {"on": true}, {"click": "Next"}, {"key": 77}, {"size": [w, h]} (its edge pulled, DIP), {"save": "file"}
                "mini" => mini(app, &cmd, cx),
                // the shape of the song in the seek bar
                "wave" => app.wave_state(),
                // the next image, written to a file as the graphics card drew it (blue, green, red, 255): {"save": "…"};
                // then its size, once it is written
                "picture" => {
                    if let Some(path) = cmd["save"].as_str() {
                        app.shoot = Some((path.into(), None));
                        cx.repaint();
                    }
                    json!(app.shoot.as_ref().and_then(|s| s.1))
                }
                "repaint" => {
                    cx.repaint();
                    json!({ "ok": true })
                }
                "overlay" => {
                    if let Some(on) = cmd["on"].as_bool() {
                        app.set_overlay(on, cx);
                    }
                    if let Some(on) = cmd["edit"].as_bool() {
                        app.overlay_edit(on, cx);
                    }
                    if let Some(r) = cmd["rect"].as_array()
                        && let Some(o) = &app.overlay
                    {
                        let v: Vec<i32> = r.iter().map(|x| x.as_i64().unwrap_or(0) as i32).collect();
                        if v.len() == 4 {
                            o.place([v[0], v[1], v[2], v[3]]);
                        }
                    }
                    // the next surfaces and images that fail (the graphics driver started again)
                    if let (Some(f), Some(o)) = (cmd["fail"].as_array(), &mut app.overlay) {
                        let n = |i: usize| f.get(i).and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                        o.fail = (n(0), n(1));
                    }
                    if cmd["look"].as_bool() != Some(true) {
                        app.overlay_paint();
                    }
                    // the picture, for the script to lay over a game of its own
                    if let Some(path) = cmd["save"].as_str()
                        && let Some((w, h, px)) = app.overlay.as_ref().and_then(|o| o.pixels())
                    {
                        let _ = std::fs::write(path, &px);
                        json!({ "w": w, "h": h })
                    } else {
                        let o = app.overlay.as_ref();
                        json!({
                            "made": o.is_some(),
                            "on": o.is_some_and(|o| o.on),
                            "editing": o.is_some_and(|o| o.editing),
                            "rect": o.map(|o| o.rect()),
                            "minimized": app.win.is_minimized(),
                            "theme": app.set.overlay_theme,
                            "sung": app.overlay_sung(),
                            "images": o.map(|o| o.images),
                            "kept_rect": app.set.overlay_rects.get(&app.set.overlay_theme),
                        })
                    }
                }
                // the buttons under the window's preview in the taskbar; "click": the message a real click sends
                "thumb" => {
                    if let Some(id) = cmd["click"].as_u64() {
                        use windows::Win32::{
                            Foundation::{LPARAM, WPARAM},
                            UI::{
                                Shell::THBN_CLICKED,
                                WindowsAndMessaging::{PostMessageW, WM_COMMAND},
                            },
                        };
                        let wp = WPARAM(((THBN_CLICKED as usize) << 16) | id as usize);
                        unsafe {
                            let _ = PostMessageW(Some(app.win.hwnd), WM_COMMAND, wp, LPARAM(0));
                        }
                    }
                    // the pictures as Windows draws them, for the script to look at
                    if let Some(path) = cmd["save"].as_str()
                        && let Some((w, h, px)) = app.thumb.as_ref().and_then(|t| t.picture())
                    {
                        let _ = std::fs::write(path, &px);
                        json!({ "w": w, "h": h })
                    } else {
                        json!(app.thumb.as_ref().map(|t| t.state()))
                    }
                }
                // the stage (the video and the words alone): on or off, its style, and the words on screen
                "stage" => {
                    if let Some(on) = cmd["on"].as_bool()
                        && on != app.stage.on
                    {
                        app.toggle_stage();
                    }
                    if let Some(one) = cmd["one"].as_bool() {
                        app.set.stage_one = one;
                    }
                    // a shake held (0 to 1), or let go with a negative number
                    if let Some(s) = cmd["shake"].as_f64() {
                        app.stage.shake_held = (s >= 0.0).then_some(s as f32);
                    }
                    cx.repaint();
                    // the images drawn since the last ask: (ms since the one before, ms spent on the stage, glass made)
                    let perf = if cmd["perf"].as_bool() == Some(true) { std::mem::take(&mut app.stage.perf) } else { Vec::new() };
                    json!({ "on": app.stage.on, "one": app.set.stage_one, "seen": app.stage.seen, "perf": perf, "shake": app.stage.shake })
                }
                // yt-dlp: is it there, is it being fetched, does it come by itself
                "tools" => json!({ "ytdlp": crate::yt::have_ytdlp(), "busy": app.tools_busy, "auto": app.tools_auto.is_some(), "then": app.tools_then }),
                // the lyrics translated under their lines
                "translation" => app.translation_state(),
                // the lyrics' lines in Latin letters under them
                "latin" => app.latin_state(),
                // a crossfade of the songs on screen (the picture and the words with the sound)
                "xf" => {
                    let mut v = app.cross_state();
                    if cmd["log"].as_bool() == Some(true) {
                        v["log"] = json!(app.xf_log);
                    }
                    if cmd["clear"].as_bool() == Some(true) {
                        app.xf_log.clear();
                        app.xf_events.clear();
                        app.xf_audio_start = None;
                    }
                    v
                }
                // a button of Windows' media controls, as its ButtonPressed event gives it: {"button": "play"}
                // (play, pause, next, previous); never a real key press
                "media" => {
                    use windows::Media::SystemMediaTransportControlsButton as B;
                    let b = match cmd["button"].as_str().unwrap_or("") {
                        "play" => Some(B::Play),
                        "pause" => Some(B::Pause),
                        "next" => Some(B::Next),
                        "previous" => Some(B::Previous),
                        _ => None,
                    };
                    match b {
                        Some(b) => {
                            crate::smtc::pressed(app, b, cx);
                            json!({ "ok": true, "playing": app.st.playing })
                        }
                        None => json!({ "error": "no such button" }),
                    }
                }
                // the queue changed by something else while a menu stays open (a Jam's op, the radio): {"remove": i}
                // takes the song at place i out, {"add": key} puts a song at the end
                "queue_change" => {
                    if let Some(i) = cmd["remove"].as_u64() {
                        app.queue_remove(i as usize, cx);
                    }
                    if let Some(k) = cmd["add"].as_str() {
                        app.queue.push(k.to_string());
                    }
                    cx.repaint();
                    json!({ "queue": app.queue, "qpos": app.qpos, "menu": app.menu.is_some() })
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
    rx.recv_timeout(Duration::from_secs(30)).unwrap_or_else(|_| json!({ "error": "timeout" }).to_string())
}

fn state(app: &mut App) -> Value {
    let cur = app.current().cloned();
    let modal = app.modal.as_ref().map(|m| format!("{m:?}"));
    let mut v = state_main(app, cur, modal);
    v["loose"] = json!(app.loose.iter().filter_map(|k| app.lib.tracks.get(k)).map(|t| json!([t.key, t.artist, t.title, t.upload])).collect::<Vec<_>>());
    v["loose_first"] = json!(app.loose_first);
    // what the dialog wrote in its last image, and its box
    let b = app.modal_texts.1;
    v["modal_texts"] = json!(app.modal_texts.0);
    v["modal_box"] = json!([b.x, b.y, b.w, b.h]);
    v["output"] = json!(app.st.output);
    v["following"] = json!(app.st.following);
    // the song in Windows' media overlay (Settings > Notifications)
    v["smtc"] = json!(app.smtc.as_ref().is_some_and(|s| s.enabled()));
    v
}

/// "Play on": pretended outputs changed (only when the test started with them), and where the sound goes.
fn outputs(app: &mut App, cmd: &Value) -> Value {
    use crate::devices::fake;
    let asked = fake::with(|f| {
        if let Some(s) = cmd["set"].as_str() {
            f.outs = fake::parse(s);
        }
        if let Some(d) = cmd.get("default") {
            f.default = d.as_str().map(String::from);
        }
        if let Some(b) = cmd["bt"].as_str() {
            f.answer = b.to_string();
        }
        f.asked.clone()
    });
    let st = app.engine.status();
    json!({
        "pretended": asked.is_some(),
        "asked": asked,
        "list": crate::devices::list().iter().map(|o| json!({ "id": o.id, "name": o.name, "bt": o.bluetooth, "on": o.on })).collect::<Vec<_>>(),
        "default": crate::devices::default_id(),
        "engine": st.output,
        "following": st.following,
        "device_ok": st.device_ok,
        "resting": st.resting,
        "setting": app.set.output,
        "connecting": app.outs.connecting,
        "failed": app.outs.failed,
        "opened": app.outs.opened,
    })
}

fn state_main(app: &mut App, cur: Option<crate::library::Track>, modal: Option<String>) -> Value {
    json!({
        "view": format!("{:?}", app.view),
        "glass": app.set.glass,
        "glass_chosen": app.set.glass_chosen,
        "query": app.query,
        "results": app.results.len(),
        "local_results": app.local_results.len(),
        "searching": app.searching,
        "current": cur.as_ref().map(|t| json!({ "key": t.key, "title": t.title, "artist": t.artist, "liked": t.liked, "local": t.local() })),
        "loading": app.loading,
        "playing": app.st.playing,
        "pos": app.st.pos,
        "dur": app.st.dur,
        "buffering": app.st.buffering,
        "device_ok": app.st.device_ok,
        "queue": app.queue.len(),
        "qpos": app.qpos,
        "prepared": app.prepared.as_ref().map(|p| p.1.clone()),
        "now_open": app.now_open,
        "full": app.full.is_some(),
        "panel": format!("{:?}", app.panel),
        "lyrics": app.lyrics.as_ref().map(|(k, a)| {
            let l = a.lyrics.as_ref();
            json!({ "key": k, "found": l.is_some(), "synced": l.is_some_and(|l| l.synced), "lines": l.map(|l| l.lines.len()), "source": l.map(|l| l.source.clone()),
                    "shift": l.map(|l| l.shift), "why": format!("{:?}", a.why), "current": l.and_then(|l| l.current(app.st.pos)),
                    "timing": l.map(|l| format!("{:?}", l.timing)), "timed_lines": l.map(|l| l.words.iter().filter(|w| !w.is_empty()).count()),
                    "words_asked": app.words_asked })
        }),
        "lyrics_loading": app.lyrics_loading,
        "now_panel": format!("{:?}", app.now_panel),
        "now_p": app.now_p.x,
        "motion": app.motion.as_ref().map(|(k, m)| json!({ "album": k, "frames": m.frames.len() })),
        "gif": app.gif.as_ref().map(|g| json!({ "w": g.w, "h": g.h, "count": g.count })),
        "modal": modal,
        "menu": app.menu.as_ref().map(|m| m.items.iter().map(|i| i.0.clone()).collect::<Vec<_>>()),
        "toast": app.toast.as_ref().map(|(t, _)| t.clone()),
        "playlists": app.lib.playlists.iter().map(|p| json!({ "id": p.id, "name": p.name, "n": p.tracks.len() })).collect::<Vec<_>>(),
        "tracks": app.lib.tracks.len(),
        "liked": app.lib.liked().len(),
        "downloads": app.downloads.iter().map(|(k, d)| json!({ "key": k, "state": format!("{d:?}") })).collect::<Vec<_>>(),
        "settings": serde_json::to_value(&app.set).unwrap_or_default(),
        "accent": format!("{:?}", app.pal.accent),
        "dark": app.pal.dark,
        "scroll": app.scroll,
        "content_h": app.content_h,
        "log": app.log,
        "hwnd": app.win.hwnd.0 as isize,
        "more": more(app),
    })
}

/// The cache, the music video and the explicit/clean replacement.
fn more(app: &App) -> Value {
    json!({
        "cache": crate::cache::report().map(|r| json!({ "bytes": r.bytes, "songs": r.songs, "freed": r.freed })),
        "one_offs": app.cache_offs.waiting.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>(),
        "clip": app.clip_state(),
        "clip_other": app.clip_other_state(),
        "versions": app.versions.as_ref().map(|v| json!({ "done": v.done, "total": v.total, "replaced": v.replaced })),
        "swaps": app.lib.swaps.len(),
        "results_keys": app.results.clone(),
        // the network away, the song ready to go on, the end of the queue
        "waiting": app.trouble.wait.as_ref().map(|w| json!([w.key, app.start_pos])),
        "failures": app.trouble.failures,
        "resume": app.resume,
        "place": app.shown_position().0,
        "queue_over": app.queue_over,
        // the loudness correction of the song playing, in dB
        "engine_gain": app.engine.status().gain_db,
        "gain": app.cur.as_ref().and_then(|c| app.lib.tracks.get(&c.1)).map(|t| app.gain(t)),
        "tags": crate::ui::tags::hook(app),
        "smart": crate::ui::smart::hook(app),
        "song": crate::ui::song::hook(app),
    })
}
