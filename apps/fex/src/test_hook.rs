//! Prise d'essai : un script pilote la fenêtre sans toucher à la souris ni au clavier de l'utilisateur.
//! Elle n'existe que dans une compilation `--features test-hook`, et ne s'ouvre que si la variable
//! PLUME_FEX_TEST_PORT est définie. Protocole : une commande JSON par ligne sur 127.0.0.1, une réponse par ligne.

use crate::{
    app::{
        App, LIST_TOP, ROW_H,
        model::{Load, Location},
    },
    ui::{Button, Cx, Event, Handler, Mods, Pt, Sender, Window, pt},
};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering::Relaxed},
        mpsc,
    },
    time::Duration,
};

/// What the slow folders of the tests have seen: reads under way and at most at once; and the previews read.
static READING: AtomicUsize = AtomicUsize::new(0);
static MOST_READING: AtomicUsize = AtomicUsize::new(0);
static PREVIEWS: AtomicUsize = AtomicUsize::new(0);

thread_local! { static SHOT: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) }; }

/// « shot »: the picture asked for is written once the window is drawn. It is read where it is drawn: no screen shows it.
pub fn painted(c: &mut plume_ui::Canvas) {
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

/// The window takes this size (in its own units), without coming to the front.
fn resize(win: &Window, w: f32, h: f32) {
    use windows::Win32::UI::{
        HiDpi::GetDpiForWindow,
        WindowsAndMessaging::{SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SetWindowPos},
    };
    // SAFETY: the window of this thread
    unsafe {
        let k = GetDpiForWindow(win.hwnd) as f32 / 96.0;
        let _ = SetWindowPos(win.hwnd, None, 0, 0, (w * k) as i32, (h * k) as i32, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

/// PLUME_FEX_TEST_SLOW names a text file of lines « milliseconds|path »: the disk takes that long to answer about this path
/// and what it contains, like a server that is far away or switched off. The file is read at each call.
pub fn slow(p: &Path) {
    if let Some(time) = slowness(p) {
        std::thread::sleep(time);
    }
}

fn slowness(p: &Path) -> Option<Duration> {
    let list = std::fs::read_to_string(std::env::var_os("PLUME_FEX_TEST_SLOW")?).ok()?;
    let (ms, _) = list.lines().filter_map(|l| l.split_once('|')).find(|(_, at)| p.starts_with(at))?;
    ms.parse().ok().map(Duration::from_millis)
}

/// The same for the read of a folder, counted when it is slow.
pub fn slow_list(p: &Path) {
    let Some(time) = slowness(p) else { return };
    let now = READING.fetch_add(1, Relaxed) + 1;
    MOST_READING.fetch_max(now, Relaxed);
    std::thread::sleep(time);
    READING.fetch_sub(1, Relaxed);
}

pub fn slow_preview(p: &Path) {
    PREVIEWS.fetch_add(1, Relaxed);
    slow(p);
}

pub fn start(win: Window) {
    let Some(port) = std::env::var("PLUME_FEX_TEST_PORT").ok().and_then(|p| p.parse::<u16>().ok()) else { return };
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
                let reply = run(&sender, line.trim());
                if writeln!(out, "{reply}").is_err() {
                    break;
                }
            }
        }
    });
}

/// Exécute une commande sur le fil de l'interface et attend sa réponse.
fn run(sender: &Sender, line: &str) -> String {
    let Ok(cmd) = serde_json::from_str::<Value>(line) else { return json!({ "error": "bad json" }).to_string() };
    let (tx, rx) = mpsc::channel();
    let sent = sender.send(move |h, cx| {
        let out = match h.as_any().downcast_mut::<App>() {
            Some(app) => exec(app, &cmd, cx),
            None => json!({ "error": "no app" }),
        };
        let _ = tx.send(out.to_string());
    });
    if !sent {
        return json!({ "error": "window closed" }).to_string();
    }
    rx.recv_timeout(Duration::from_secs(15)).unwrap_or_else(|_| json!({ "error": "timeout" }).to_string())
}

fn mods(cmd: &Value) -> Mods {
    let b = |k: &str| cmd.get(k).and_then(Value::as_bool).unwrap_or(false);
    Mods { ctrl: b("ctrl"), shift: b("shift"), alt: b("alt") }
}

/// Le point visé : `id` (« Back », « Nav(2) », « Row(5) »…) ou `x`, `y`.
fn point(app: &App, cmd: &Value) -> Option<Pt> {
    if let Some(id) = cmd.get("id").and_then(Value::as_str) {
        if let Some(n) = id.strip_prefix("Row(").and_then(|r| r.strip_suffix(')')).and_then(|n| n.parse::<usize>().ok()) {
            let l = app.lay.list;
            // en vignettes : le milieu de la case
            if app.set.thumbs {
                let r = app.tile_rect(n);
                return Some(pt(r.x + r.w / 2.0, r.y + r.h / 2.0));
            }
            let y = l.y + LIST_TOP + n as f32 * ROW_H - app.tab().scroll + ROW_H / 2.0;
            // « blank » : dans le vide à droite du nom plutôt que sur le nom
            let x = if cmd.get("blank").and_then(Value::as_bool).unwrap_or(false) { l.right() - 60.0 } else { l.x + 44.0 };
            return Some(pt(x, y));
        }
        if id == "List" {
            let l = app.lay.list;
            return Some(pt(l.x + l.w / 2.0, l.bottom() - 12.0));
        }
        return app.hits.iter().rev().find(|(_, h)| format!("{h:?}") == id).map(|(r, _)| pt(r.x + r.w / 2.0, r.y + r.h / 2.0));
    }
    Some(pt(cmd.get("x")?.as_f64()? as f32, cmd.get("y")?.as_f64()? as f32))
}

fn loc_text(loc: &Location) -> String {
    match loc {
        Location::ThisPc => "pc".into(),
        Location::Path(p) => p.display().to_string(),
        Location::Search { query, .. } => format!("search:{query}"),
        Location::Remote { server, path } => Location::remote_url(server, path),
    }
}

fn state(app: &App) -> Value {
    let tab = app.tab();
    let rows = tab.rows();
    let first = ((tab.scroll - LIST_TOP) / ROW_H).floor().max(0.0) as usize;
    let visible: Vec<&str> = (first..rows.min(first + 60)).map(|r| tab.item(r).name.as_str()).collect();
    let r4 = |r: crate::ui::Rect| json!([r.x, r.y, r.w, r.h]);
    json!({
        "tabs": app.tabs.iter().map(|t| json!({ "title": app.title_of(&t.loc), "loc": loc_text(&t.loc) })).collect::<Vec<_>>(),
        "cur": app.cur,
        "loc": loc_text(&tab.loc),
        "title": app.title_of(&tab.loc),
        "load": match &tab.load { Load::Ready => "ready".to_string(), Load::Loading(_) => "loading".to_string(), Load::Failed(m) => format!("failed: {m}") },
        "stale": tab.stale,
        "rows": rows,
        "items": tab.items.len(),
        "sel": tab.selected_names(),
        "sel_count": tab.sel_count,
        "sel_size": tab.sel_size,
        "focus": tab.focus,
        "focus_name": tab.focus.filter(|&f| f < rows).map(|f| tab.item(f).name.clone()),
        "anchor": tab.anchor,
        "scroll": tab.scroll,
        "target": tab.target,
        "max_scroll": app.lay.max_scroll,
        "filter": tab.filter,
        "sort": format!("{:?}", tab.sort),
        "search_sort": format!("{:?}", tab.search_sort.0),
        "search_asc": tab.search_sort.1,
        "cols": app.columns().iter().map(|(col, x, w)| json!([format!("{col:?}"), x, w])).collect::<Vec<_>>(),
        "folder_sizes": app.set.folder_sizes,
        "thumbs": app.set.thumbs,
        "icon_size": app.set.icon_size,
        "tile": [app.tile().w, app.tile().h],
        "transfer": app.busy().filter(|r| r.stoppable).map(|r| json!({ "done": r.work.done.load(std::sync::atomic::Ordering::Relaxed), "total": r.work.total.load(std::sync::atomic::Ordering::Relaxed) })),
        "awake": plume_ui::awake::held().0,
        "grid_cols": app.grid_cols(),
        "thumbs_ready": app.thumbs_ready(),
        "preview": {
            "on": app.set.preview,
            "shown": app.lay.preview.w > 0.0,
            "path": app.preview.path.as_ref().map(|p| p.display().to_string()),
            "kind": match &app.preview.content {
                crate::app::preview::Content::Loading => "loading",
                crate::app::preview::Content::Image(..) => "image",
                crate::app::preview::Content::Text(_) => "text",
                crate::app::preview::Content::Folder(_) => "folder",
                crate::app::preview::Content::Online => "online",
                crate::app::preview::Content::Info => "info",
            },
            "text": match &app.preview.content { crate::app::preview::Content::Text(t) => t.chars().take(200).collect::<String>(), _ => String::new() },
            "size": match &app.preview.content { crate::app::preview::Content::Image(_, w, h, _) => vec![*w, *h], _ => vec![] },
            "count": match &app.preview.content { crate::app::preview::Content::Folder(n) => *n, _ => None },
        },
        "sizes": (0..rows.min(first + 60)).skip(first).map(|r| { let it = tab.item(r); (!it.is_dir() || it.sized).then_some(it.size) }).collect::<Vec<_>>(),
        "hwnd": app.win.hwnd.0 as isize,
        "maximized": unsafe { windows::Win32::UI::WindowsAndMessaging::IsZoomed(app.win.hwnd).as_bool() },
        "asc": tab.asc,
        "edit": app.edit.as_ref().map(|e| format!("{e:?}")),
        "edit_text": app.win.edit_text(),
        "edit_rect": r4(app.edit_rect),
        "row_h": ROW_H,
        "first_row": first,
        "visible": visible,
        "nav": app.nav_rows.iter().map(|n| n.label.clone()).collect::<Vec<_>>(),
        "nav_kinds": app.nav_rows.iter().map(|n| format!("{:?}", n.kind)).collect::<Vec<_>>(),
        "nav_dim": app.nav_rows.iter().map(|n| n.dim).collect::<Vec<_>>(),
        "nav_scroll": app.nav_scroll,
        "recent": app.set.recent.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
        "show_recent": app.set.show_recent,
        "quick_order": app.set.quick_order.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
        "pinned": app.set.pinned.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
        "categories": app.set.categories.iter().map(|c| json!({
            "name": c.name, "color": c.color, "open": c.open,
            "folders": c.folders.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "panels": app.panels.iter().map(|p| json!({
            "id": p.id,
            "dir": p.dir.display().to_string(),
            "rows": p.items.iter().map(|it| it.name.clone()).collect::<Vec<_>>(),
            "sel": p.items.iter().filter(|it| it.sel).map(|it| it.name.clone()).collect::<Vec<_>>(),
            "ready": p.load == crate::app::panel::PLoad::Ready,
            "rect": r4(p.rect),
        })).collect::<Vec<_>>(),
        "undo": app.undo.len(),
        "toast_undo": app.toast_undo,
        "quick": app.quick,
        "toast": app.toast.as_ref().map(|t| t.0.clone()),
        "took_ms": tab.took_ms,
        "generation": tab.generation,
        "most_reading": MOST_READING.load(Relaxed),
        "previews": PREVIEWS.load(Relaxed),
        "thumbs_received": app.thumbs.received,
        "free": tab.loc.path().and_then(|p| app.drives.iter().find(|d| p.starts_with(&d.root))).map(|d| d.free),
        "total": tab.total,
        "busy": app.busy().map(|b| b.label.clone()),
        "sheet": app.sheet.as_ref().map(|s| json!({
            "kind": match &s.kind {
                crate::app::sheet::SheetKind::Lock { format, rar, .. } => format!("lock:{format:?}:{rar}"),
                crate::app::sheet::SheetKind::Unlock { .. } => "unlock".to_string(),
                crate::app::sheet::SheetKind::Connect => "connect".to_string(),
                crate::app::sheet::SheetKind::Secret { server, prompt, secret, .. } => format!("secret:{server}:{secret}:{prompt}"),
                crate::app::sheet::SheetKind::Delete { names, .. } => format!("delete:{}", names.len()),
                crate::app::sheet::SheetKind::Upload { clashes, .. } => format!("upload:{}", clashes.join("|")),
                crate::app::sheet::SheetKind::Risky { server, name, .. } => format!("risky:{server}:{name}"),
                crate::app::sheet::SheetKind::Taken { names, .. } => format!("taken:{}", names.join("|")),
                crate::app::sheet::SheetKind::Closing { label } => format!("closing:{label}"),
                crate::app::sheet::SheetKind::Names(b) => format!("names:{:?}:{}", b.way, b.problems()),
                crate::app::sheet::SheetKind::HostKey { server, key_type, fingerprint, .. } => format!("hostkey:{server}:{key_type}:{fingerprint}"),
            },
            "error": s.error,
            "reveal": s.reveal,
            "names": match &s.kind { crate::app::sheet::SheetKind::Names(b) => b.plan.iter().map(|p| p.0.clone()).collect(), _ => vec![] },
        })),
        "index_ready": app.ix.is_ready(),
        "index_asleep": app.ix.sleeping(),
        "index_count": app.ix.progress.entries.load(std::sync::atomic::Ordering::Relaxed),
        "everywhere": app.set.search_everywhere,
        "search_kind": format!("{:?}", app.search_opts.kind),
        "search_match": { "case": app.search_opts.case, "word": app.search_opts.word, "path": app.search_opts.path, "regex": app.search_opts.regex, "content": app.search_opts.content },
        "folders": (0..rows.min(first + 60)).skip(first).map(|r| tab.item(r).folder.as_ref().map(|f| f.display().to_string())).collect::<Vec<_>>(),
        "can_back": !tab.back.is_empty(),
        "can_forward": !tab.fwd.is_empty(),
        "hover": app.hover.map(|h| format!("{h:?}")),
        "drag": format!("{:?}", app.drag).split([' ', '{', '(']).next().unwrap_or("").to_string(),
        "drop_hl": app.drop_hl.map(|h| format!("{h:?}")),
        "dark": app.theme.dark,
        "lang": app.s.lang.code(),
        // the language of the interface, among all of Plume's (`lang` above: its English or French base)
        "ui_lang": plume_ui::lang::current().code(),
        "show_hidden": app.set.show_hidden,
        "lay": { "w": app.lay.w, "nav": r4(app.lay.nav), "list": r4(app.lay.list), "addr": r4(app.lay.addr), "search": r4(app.lay.search) },
    })
}

fn exec(app: &mut App, cmd: &Value, cx: &mut Cx) -> Value {
    let name = cmd.get("cmd").and_then(Value::as_str).unwrap_or("");
    let text = |k: &str| cmd.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let vk = cmd.get("vk").and_then(Value::as_u64).unwrap_or(0) as u16;
    match name {
        "state" => return state(app),
        "hits" => {
            return Value::Array(app.hits.iter().map(|(r, id)| json!({ "id": format!("{id:?}"), "rect": [r.x, r.y, r.w, r.h] })).collect());
        }
        "names" => {
            let tab = app.tab();
            let from = cmd.get("from").and_then(Value::as_u64).unwrap_or(0) as usize;
            let count = cmd.get("count").and_then(Value::as_u64).unwrap_or(100) as usize;
            return Value::Array((from..tab.rows().min(from + count)).map(|r| json!(tab.item(r).name)).collect());
        }
        "mouse" => {
            let Some(p) = point(app, cmd) else { return json!({ "error": "no such target" }) };
            let m = mods(cmd);
            let button = match text("button").as_str() {
                "right" => Button::Right,
                "middle" => Button::Middle,
                "back" => Button::Back,
                "forward" => Button::Forward,
                _ => Button::Left,
            };
            match text("type").as_str() {
                "move" => app.event(Event::MouseMove { p, mods: m }, cx),
                "down" => {
                    app.event(Event::MouseMove { p, mods: m }, cx);
                    app.event(Event::MouseDown { p, button, clicks: 1, mods: m }, cx);
                }
                "up" => app.event(Event::MouseUp { p, button, mods: m }, cx),
                "dblclick" => {
                    app.event(Event::MouseMove { p, mods: m }, cx);
                    app.event(Event::MouseDown { p, button, clicks: 1, mods: m }, cx);
                    app.event(Event::MouseUp { p, button, mods: m }, cx);
                    app.event(Event::MouseDown { p, button, clicks: 2, mods: m }, cx);
                    app.event(Event::MouseUp { p, button, mods: m }, cx);
                }
                "wheel" => {
                    let dy = cmd.get("dy").and_then(Value::as_f64).unwrap_or(-1.0) as f32;
                    app.event(Event::Wheel { p, dx: 0.0, dy, mods: m }, cx);
                }
                _ => {
                    app.event(Event::MouseMove { p, mods: m }, cx);
                    app.event(Event::MouseDown { p, button, clicks: 1, mods: m }, cx);
                    app.event(Event::MouseUp { p, button, mods: m }, cx);
                }
            }
            return json!({ "ok": true, "x": p.x, "y": p.y });
        }
        "key" => app.event(Event::Key { vk, mods: mods(cmd), repeat: false }, cx),
        "char" => text("s").chars().for_each(|ch| app.event(Event::Char(ch), cx)),
        // saisie dans le champ ouvert, comme si l'utilisateur l'avait tapée
        "edit" => {
            let t = text("text");
            app.win.edit_set_text(&t);
            app.event(Event::EditChanged(t), cx);
        }
        "editkey" => app.event(Event::EditKey { vk, mods: mods(cmd) }, cx),
        // the free space shown is forgotten: only a new read of the folder can bring it back
        "forget_free" => app.drives.iter_mut().for_each(|d| d.free = 0),
        "nav" => {
            let p = text("path");
            app.navigate(if p == "pc" { Location::ThisPc } else { Location::Path(PathBuf::from(p)) });
        }
        "active" => app.event(Event::Active(cmd.get("on").and_then(Value::as_bool).unwrap_or(true)), cx),
        // les menus ne s'affichent plus : ils notent leurs entrées et « cliquent » celle désignée par `choose`
        "menu" => crate::shell::menu::test::TEST.with(|t| {
            let mut t = t.borrow_mut();
            t.on = true;
            t.choose = cmd.get("choose").and_then(Value::as_str).map(str::to_string);
            t.last.clear();
        }),
        // glisser-déposer : le dossier qui recevrait un dépôt au point visé (rien n'est déposé)
        "drop_at" => {
            let p = if cmd.get("leave").is_some() { None } else { point(app, cmd) };
            let path = app.drop_at(p);
            return json!({ "path": path.map(|p| p.display().to_string()), "highlight": app.drop_hl.map(|h| format!("{h:?}")) });
        }
        // des fichiers déposés sur la fenêtre, comme les apporte le glisser-déposer de Windows (vers un serveur)
        "drop_files" => {
            let paths: Vec<PathBuf> =
                cmd.get("paths").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(PathBuf::from).collect()).unwrap_or_default();
            return json!({ "taken": app.remote_drop(Some(&paths)) });
        }
        "last_drag" => return crate::shell::dnd::LAST_DRAG.with(|d| json!(d.borrow().iter().map(|p| p.display().to_string()).collect::<Vec<_>>())),
        // the place of a row's tile, in an icon view
        "tile" => {
            let r = app.tile_rect(cmd.get("row").and_then(Value::as_u64).unwrap_or(0) as usize);
            return json!([r.x, r.y, r.w, r.h]);
        }
        "size" => {
            let n = |k: &str| cmd.get(k).and_then(Value::as_f64).unwrap_or(0.0) as f32;
            let (w, h) = (n("w"), n("h"));
            cx.after(move |win| resize(win, w, h));
        }
        "shot" => SHOT.with(|s| *s.borrow_mut() = Some(PathBuf::from(text("file")))),
        // where the last menu would have opened, in the window's own units
        "menu_at" => {
            let (at, zero, one) = (
                crate::shell::menu::test::TEST.with(|t| t.borrow().at),
                app.win.to_screen(crate::ui::pt(0.0, 0.0)),
                app.win.to_screen(crate::ui::pt(100.0, 0.0)),
            );
            let k = (one.0 - zero.0) as f32 / 100.0;
            return json!([(at.0 - zero.0) as f32 / k, (at.1 - zero.1) as f32 / k]);
        }
        "menu_last" => return crate::shell::menu::test::TEST.with(|t| json!(t.borrow().last)),
        "shell_labels" => return json!(crate::shell::menu::shell_menu_labels(&app.win, &app.tab().selected_paths())),
        "close" => cx.after(|w| w.close()),
        _ => return json!({ "error": format!("unknown command: {name}") }),
    }
    cx.repaint();
    json!({ "ok": true })
}
