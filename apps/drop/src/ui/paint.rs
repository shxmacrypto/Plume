//! Drawing the window from the app's state: the column on the left (QR code, devices), the page (what has just arrived,
//! sending, history), the settings, the question when a device asks to connect, the menus and the messages.

use super::{App, Id, MenuOf, PANE_W, RowAct, View, WIDE, lang_choices, lang_index};
use crate::{
    hub::DevState,
    i18n::{fill, french, tr},
    settings::{Dir, Entry, Kind, State},
    thumb::{self, Pix},
    util::size_words,
};
use plume_ui::{
    Align, Btn, Canvas, Color, EditStyle, Font, PaintCx, Rect, St,
    icons::{self, Icon, Part::*},
    parts::{self, BTN_H, BTN_SMALL_H, MenuItem, NAV_H, PAGE_PAD, TITLE_H, Word},
    rect,
};
use std::rc::Rc;
use windows::{
    Win32::Graphics::Imaging::{
        GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapPaletteTypeMedianCut,
        WICDecodeMetadataCacheOnLoad,
    },
    core::Interface,
};

const LOGO: &[u8] = include_bytes!("../../../../assets/brand/plume-drop-256.png");

const ARROW_UP: Icon = Icon { name: "DROP_ARROW_UP", vb: 16.0, parts: &[P("M8 13V3.5M3.8 7.7 8 3.5l4.2 4.2")] };
const ARROW_DOWN: Icon = Icon { name: "DROP_ARROW_DOWN", vb: 16.0, parts: &[P("M8 3v9.5M3.8 8.3 8 12.5l4.2-4.2")] };
const PHONE: Icon = Icon { name: "DROP_PHONE", vb: 16.0, parts: &[R(4.5, 1.8, 7.0, 12.4, 1.8), P("M7.2 11.8h1.6")] };
const LINK: Icon = Icon {
    name: "DROP_LINK",
    vb: 16.0,
    parts: &[P("M6.8 9.2a2.6 2.6 0 0 0 3.7 0l2-2a2.6 2.6 0 0 0-3.7-3.7l-.6.6"), P("M9.2 6.8a2.6 2.6 0 0 0-3.7 0l-2 2a2.6 2.6 0 0 0 3.7 3.7l.6-.6")],
};
const TEXT: Icon = Icon { name: "DROP_TEXT", vb: 16.0, parts: &[P("M3 4h10M3 8h10M3 12h6")] };
const INBOX: Icon =
    Icon { name: "DROP_INBOX", vb: 16.0, parts: &[P("M8 2.5v6M5.2 6 8 8.8 10.8 6"), P("M2.5 9.5v2.5a1.5 1.5 0 0 0 1.5 1.5h8a1.5 1.5 0 0 0 1.5-1.5V9.5")] };
const OPEN: Icon = Icon {
    name: "DROP_OPEN",
    vb: 16.0,
    parts: &[P("M9.5 2.5h4v4M13.5 2.5 7.5 8.5M12 9.5V12a1.5 1.5 0 0 1-1.5 1.5H4A1.5 1.5 0 0 1 2.5 12V5.5A1.5 1.5 0 0 1 4 4h2.5")],
};

fn png(wic: &IWICImagingFactory, bytes: &'static [u8]) -> Option<IWICBitmapSource> {
    unsafe {
        let stream = wic.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let decoder = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad).ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&frame, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
        conv.cast::<IWICBitmapSource>().ok()
    }
}

/// Local day and time of a moment (seconds since 1970): (year, month, day, hour, minute).
fn local(at: u64) -> (u16, u16, u16, u16, u16) {
    use windows::Win32::{
        Foundation::{FILETIME, SYSTEMTIME},
        System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
    };
    let ticks = (at + 11_644_473_600) * 10_000_000;
    let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let (mut utc, mut loc) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        if FileTimeToSystemTime(&ft, &mut utc).is_err() || SystemTimeToTzSpecificLocalTime(None, &utc, &mut loc).is_err() {
            return (0, 0, 0, 0, 0);
        }
    }
    (loc.wYear, loc.wMonth, loc.wDay, loc.wHour, loc.wMinute)
}

/// "14:32" today, "Nov 9" (or "9 nov.") before.
pub fn when(at: u64) -> String {
    let (y, mo, d, h, mi) = local(at);
    let (ty, tmo, td, _, _) = local(crate::util::now());
    if (y, mo, d) == (ty, tmo, td) {
        return format!("{h:02}:{mi:02}");
    }
    plume_ui::dates::day_month_short(plume_ui::dates::lang(french()), d as u32, mo as u32)
}

const ROW_H: f32 = 56.0;
const GAP: f32 = 24.0;

fn st(app: &App, id: Id) -> St {
    St::of(&id, app.hover.as_ref(), app.pressed.as_ref())
}

fn button(app: &mut App, c: &mut Canvas, r: Rect, b: &Btn, id: Id) {
    c.btn(r, b, st(app, id), &id);
    app.hits.add(r, id);
}

/// A button placed from its right edge and its top; returns its left edge.
fn button_left_of(app: &mut App, c: &mut Canvas, (right, y): (f32, f32), h: f32, b: &Btn, id: Id) -> f32 {
    let w = c.btn_w(b);
    button(app, c, rect(right - w, y, w, h), b, id);
    right - w
}

/// An icon in a soft disc: green for what arrives, grey for the rest, red for what failed.
fn disc(c: &mut Canvas, r: Rect, icon: &Icon, ink: Color) {
    c.fill_round(r, r.h / 2.0, ink.fade(0.16));
    let s = (r.h * 0.5).round();
    c.icon(icon, r.centered(s, s), ink);
}

/// The name of a file's picture on the graphics card.
fn pic_key(id: u64) -> u64 {
    0x7468_0000_0000_0000 | id
}

/// The picture of a file, whole, in the middle of a soft plate.
fn plate(app: &App, c: &mut Canvas, r: Rect, id: u64, pix: &Rc<Pix>) {
    c.fill_round(r, 9.0, app.theme.fill);
    let k = ((r.w - 4.0) / pix.w as f32).min((r.h - 4.0) / pix.h as f32);
    let q = r.centered(pix.w as f32 * k, pix.h as f32 * k);
    let (wic, pix) = (app.gfx().wic.clone(), pix.clone());
    c.image(pic_key(id), q, 1.0, || unsafe {
        wic.CreateBitmapFromMemory(pix.w, pix.h, &GUID_WICPixelFormat32bppPBGRA, pix.w * 4, &pix.data).ok().and_then(|b| b.cast().ok())
    });
}

fn paint_head(app: &mut App, c: &mut Canvas, cx: &PaintCx, wide: bool) {
    app.hits.add(rect(0.0, 0.0, cx.w, TITLE_H), Id::Title);
    let wic = app.gfx().wic.clone();
    c.app_name(18.0, 180.0, "Plume Drop", cx.active, 1, || png(&wic, LOGO));
    if !wide {
        // no column on the left: the settings are in the title bar, or the way back from them
        let id = if app.view == View::Settings { Id::Back } else { Id::Settings };
        let b = if id == Id::Back { Btn::round(&icons::BACK, tr("Back")) } else { Btn::round(&icons::GEAR, tr("Settings")) };
        button(app, c, rect(cx.w - 3.0 * parts::CAPTION_W - 42.0, 6.0, BTN_H, BTN_H), &b, id);
    }
    let ids = [Id::Min, Id::Max, Id::Close];
    let hot = ids.iter().position(|i| app.hover == Some(*i));
    for (r, id) in c.window_buttons(cx.w, cx.maximized, cx.active, hot, &ids).into_iter().zip(ids) {
        app.hits.add(r, id);
    }
}

/// The QR code, black on white with its quiet zone.
fn paint_qr(c: &mut Canvas, r: Rect, text: &str, edge: Color) {
    c.fill_round(r, 16.0, Color::hex(0xffffff));
    // the white square stays visible on a light background
    c.stroke_round(r, 16.0, edge, 1.0);
    let Ok(code) = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::M) else { return };
    let n = code.width();
    // whole device pixels per module: no seams at 125 % or 150 %
    let k = c.scale();
    let cell = (((r.w - 28.0) * k / n as f32).floor().max(1.0)) / k;
    let size = cell * n as f32;
    let (ox, oy) = (c.snap(r.x + (r.w - size) / 2.0), c.snap(r.y + (r.h - size) / 2.0));
    let ink = Color::hex(0x0b160e);
    for y in 0..n {
        let mut x = 0;
        while x < n {
            if code[(x, y)] == qrcode::Color::Dark {
                let start = x;
                while x < n && code[(x, y)] == qrcode::Color::Dark {
                    x += 1;
                }
                c.fill(rect(ox + start as f32 * cell, oy + y as f32 * cell, (x - start) as f32 * cell, cell), ink);
            } else {
                x += 1;
            }
        }
    }
}

/// How to connect a phone: the code, the address, the two buttons. Returns the y below.
fn paint_connect(app: &mut App, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
    let t = app.theme.clone();
    let mut y = y;
    c.text(tr("Scan with your phone"), rect(x, y, w, 24.0), Font::Large, t.t1, Align::Left);
    y += 28.0;
    let sub = tr("Open the camera and point it at the code. Same Wi-Fi, nothing to install.");
    let h = c.text_height(sub, w, Font::Small);
    c.text_block(sub, rect(x, y, w, h), Font::Small, t.t2);
    y += h + 14.0;
    let side = w.min(248.0);
    let qr = rect(x + (w - side) / 2.0, y, side, side);
    let link = app.link();
    match &link {
        Some(l) => {
            let l = l.clone();
            paint_qr(c, qr, &l, t.ring);
        }
        None => {
            // no code to scan: why, in its place
            let (title, words) =
                if app.port.is_none() { (tr("Can't start"), "") } else { (tr("Not on a network"), tr("Connect this PC to Wi-Fi or Ethernet.")) };
            c.card(qr);
            disc(c, rect(qr.x + side / 2.0 - 26.0, qr.y + 52.0, 52.0, 52.0), &LINK, t.orange);
            c.text(title, rect(qr.x + 12.0, qr.y + 118.0, side - 24.0, 22.0), Font::Title, t.t1, Align::Center);
            let wh = c.text_height(words, side - 40.0, Font::Small);
            if c.text_width(words, Font::Small) <= side - 24.0 {
                c.text(words, rect(qr.x + 12.0, qr.y + 144.0, side - 24.0, 18.0), Font::Small, t.t3, Align::Center);
            } else {
                c.text_block(words, rect(qr.x + 20.0, qr.y + 144.0, side - 40.0, wh), Font::Small, t.t3);
            }
        }
    }
    y = qr.bottom() + 12.0;
    if let (Some(ip), Some(port)) = (app.ip, app.port) {
        c.text(&format!("http://{ip}:{port}"), rect(x, y, w, 20.0), Font::BodyBold, t.t1, Align::Center);
        y += 30.0;
        // two halves, each wide enough for its words
        let copied = app.copied_recently();
        let half = (w - 8.0) / 2.0;
        let copy = Btn { icon: Some(if copied { &icons::CHECK } else { &icons::COPY }), ..Btn::new(if copied { tr("Copied") } else { tr("Copy link") }) };
        let new = Btn::new(tr("New code"));
        let cw = c.btn_w(&copy).max(half).min(w - 8.0 - c.btn_w(&new).min(half));
        button(app, c, rect(x, y, cw, BTN_H), &copy, Id::CopyLink);
        button(app, c, rect(x + cw + 8.0, y, w - cw - 8.0, BTN_H), &new, Id::NewCode);
        y += BTN_H + 12.0;
    }
    // (only until a first phone has come: after that, the firewall has had its answer)
    if app.devices.is_empty() && link.is_some() {
        let note = tr("If Windows Firewall asks, allow private networks.");
        let h = c.text_height(note, w, Font::Small);
        c.text_block(note, rect(x, y, w, h), Font::Small, t.t3);
        y += h + 12.0;
    }
    y
}

/// The phones that came once. Returns the y below.
fn paint_devices(app: &mut App, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
    let t = app.theme.clone();
    if app.devices.is_empty() {
        return y;
    }
    let mut y = c.group_title(x, y + 8.0, w, tr("Devices")) - 4.0;
    for i in 0..app.devices.len() {
        let d = app.devices[i].clone();
        let r = rect(x - 8.0, y, w + 16.0, 48.0);
        let (status, ink) = match (d.state, d.connected) {
            (DevState::Pending, _) => (tr("Waiting for your OK"), t.orange),
            (_, true) => (tr("Connected"), t.accent),
            _ => (tr("Not connected"), t.t3),
        };
        app.hits.add(r, Id::DevRow(i));
        if app.hover == Some(Id::DevRow(i)) || app.hover == Some(Id::Disconnect(i)) {
            c.fill_round(r, parts::ROW_R, t.hover);
        }
        disc(c, rect(x, y + 8.0, 32.0, 32.0), &PHONE, ink);
        let tw = w - 44.0 - 36.0;
        c.text(&d.name, rect(x + 44.0, y + 5.0, tw, 20.0), Font::BodyBold, t.t1, Align::Left);
        c.text(status, rect(x + 44.0, y + 25.0, tw, 18.0), Font::Small, if ink == t.t3 { ink } else { parts::readable(ink, t.bg2) }, Align::Left);
        let what = if !d.connected && d.known { tr("Forget") } else { tr("Disconnect") };
        button(app, c, rect(r.right() - 36.0, y + 10.0, BTN_SMALL_H, BTN_SMALL_H), &Btn::round(&icons::CLOSE, what), Id::Disconnect(i));
        y += 50.0;
    }
    y + 8.0
}

/// The column on the left of a wide window.
fn paint_pane(app: &mut App, c: &mut Canvas, cx: &PaintCx) {
    let t = app.theme.clone();
    c.fill(rect(0.0, 0.0, PANE_W, cx.h), t.bg2);
    c.vline(PANE_W, 0.0, cx.h, t.sep);
    let foot = NAV_H + 24.0;
    let area = rect(0.0, TITLE_H, PANE_W, cx.h - TITLE_H - foot);
    app.pane_scroll = app.pane_scroll.clamp(0.0, (app.pane_h - area.h).max(0.0));
    let top = area.y - app.pane_scroll.round();
    c.clip(area);
    let y = paint_connect(app, c, 28.0, top + 10.0, PANE_W - 56.0);
    let y = paint_devices(app, c, 28.0, y, PANE_W - 56.0);
    c.unclip();
    app.pane_h = y - top;
    clip_hits(app, area);
    let r = rect(10.0, cx.h - NAV_H - 14.0, PANE_W - 20.0, NAV_H);
    c.nav(r, &icons::GEAR, tr("Settings"), "", st(app, Id::Settings).on(app.view == View::Settings), &Id::Settings);
    app.hits.add(r, Id::Settings);
}

/// What was registered under the title bar or the foot of the column cannot be clicked there.
fn clip_hits(app: &mut App, area: Rect) {
    let kept: Vec<(Rect, Id)> = app.hits.iter().map(|(r, id)| (r.intersect(&area), *id)).filter(|(r, _)| !r.is_empty()).collect();
    app.hits.clear();
    for (r, id) in kept {
        app.hits.add(r, id);
    }
}

/// The buttons of the card, the main one first, chosen from what they act on: the newest that has come (`App::got_last`),
/// not one that failed after it.
fn card_buttons(done: &[&Entry]) -> &'static [Id] {
    let Some(e) = done.first() else { return &[] };
    match e.kind {
        // (a program a phone sent does not start from the main button)
        Kind::File if done.len() > 1 || e.path.as_deref().is_some_and(crate::util::can_run) => &[Id::GotFolder],
        Kind::File => &[Id::GotOpen, Id::GotFolder],
        Kind::Link => &[Id::GotOpen, Id::GotCopy],
        Kind::Text => &[Id::GotCopy],
    }
}

/// The line under the name of the only thing that has come.
fn card_under(e: &Entry, copied: bool) -> String {
    match e.kind {
        Kind::File => size_words(e.size),
        Kind::Text if copied => tr("Text copied to the clipboard").to_string(),
        _ => String::new(),
    }
}

/// What has just arrived: from whom, what, and the way to it. Returns the y below.
fn paint_arrival(app: &mut App, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
    let Some((ids, device, copied)) = app.got.as_ref().map(|g| (g.ids.clone(), g.device.clone(), g.copied)) else { return y };
    // newest first, as in the history
    let all: Vec<Entry> = app.history.iter().filter(|e| ids.contains(&e.id)).cloned().collect();
    let Some(first) = all.first().cloned() else {
        app.got = None;
        return y;
    };
    let t = app.theme.clone();
    let running: Vec<&Entry> = all.iter().filter(|e| e.state == State::Running).collect();
    let done: Vec<&Entry> = all.iter().filter(|e| e.state == State::Done).collect();
    let failed = running.is_empty() && done.is_empty();
    // the buttons under the words when there is no room beside them
    let ids: &[Id] = if running.is_empty() { card_buttons(&done) } else { &[] };
    let btns: Vec<(Btn, Id)> = ids
        .iter()
        .enumerate()
        .map(|(k, id)| {
            let b = Btn::new(match id {
                Id::GotOpen => tr("Open"),
                Id::GotFolder => tr("Show in folder"),
                _ => tr("Copy"),
            });
            (if k == 0 { b.primary() } else { b }, *id)
        })
        .collect();
    let bw: f32 = btns.iter().map(|b| c.btn_w(&b.0) + 8.0).sum();
    let beside = w - 18.0 - 80.0 - bw - 60.0 > 200.0;
    let h = 100.0 + if beside || btns.is_empty() { 0.0 } else { BTN_H + 14.0 };
    let r = rect(x, y, w, h);
    c.card(r);
    if !failed {
        c.fill_round(r, parts::CARD_R, t.accent.fade(if t.dark { 0.1 } else { 0.08 }));
        c.stroke_round(r, parts::CARD_R, t.accent.fade(0.45), 1.0);
    }
    // up to three pictures, else the sign of what it is
    let mut px = x + 18.0;
    // (asked for the newest only, and a few more in case Windows has none for some: not for the whole of a big batch)
    let newest = done.iter().filter(|e| e.path.as_deref().is_some_and(thumb::pictured)).take(6);
    let pics: Vec<(u64, Rc<Pix>)> = newest.filter_map(|e| app.picture(e).map(|p| (e.id, p))).take(if w > 640.0 { 3 } else { 1 }).collect();
    if pics.is_empty() {
        disc(c, rect(px + 4.0, y + 22.0, 56.0, 56.0), if failed { &icons::CLOSE } else { entry_icon(&first) }, if failed { t.red } else { t.accent });
        px += 64.0;
    }
    for (i, (id, p)) in pics.iter().enumerate() {
        if i > 0 {
            px += 6.0;
        }
        // (the same picture is also in the history, smaller: one bitmap for both)
        plate(app, c, rect(px, y + 18.0, 64.0, 64.0), *id, p);
        px += 64.0;
    }
    let tx = px + 16.0;
    let tw = r.right() - 48.0 - if beside { bw + 8.0 } else { 0.0 } - tx;
    let from = |w: &str| format!("{w} · {}", fill(tr("from {}"), &[&device]));
    let green = parts::readable(t.accent, if t.dark { Color::hex(0x1c2a20) } else { Color::hex(0xeaf6ee) });
    let (over, title, under) = if let Some(e) = running.last() {
        let rest = if running.len() > 1 { format!(" · +{}", running.len() - 1) } else { String::new() };
        let over = if app.waiting.contains(&e.id) { tr("Waiting for {} to come back") } else { tr("Receiving from {}") };
        (fill(over, &[&device]), e.name.clone(), format!("{} / {}{rest}", size_words(e.done), size_words(e.size)))
    } else if failed {
        (from(tr("Failed")), first.name.clone(), size_words(first.size))
    } else if done.len() > 1 {
        let names: Vec<&str> = done.iter().take(4).map(|e| e.name.as_str()).collect();
        let size: u64 = done.iter().map(|e| e.size).sum();
        (from(tr("Received")), fill(tr("{} files received"), &[&done.len().to_string()]), format!("{} · {}", size_words(size), names.join(", ")))
    } else {
        let e = done[0];
        (from(tr("Received")), e.name.lines().next().unwrap_or("").chars().take(200).collect(), card_under(e, copied))
    };
    let ty = y + if under.is_empty() { 29.0 } else { 20.0 };
    c.text(&over, rect(tx, ty, tw, 18.0), Font::SmallBold, if failed { t.red } else { green }, Align::Left);
    c.text(&title, rect(tx, ty + 19.0, tw, 24.0), Font::Large, t.t1, Align::Left);
    if let Some(e) = running.last() {
        let k = if e.size > 0 { e.done as f32 / e.size as f32 } else { 0.0 };
        let aw = c.text_width(&under, Font::Small).ceil() + 4.0;
        c.progress(rect(tx, y + 71.0, (tw - aw - 12.0).max(40.0), 6.0), k, &("arrival", e.id));
        c.text(&under, rect(tx + tw - aw, y + 65.0, aw, 18.0), Font::Small, t.t2, Align::Right);
    } else {
        c.text(&under, rect(tx, ty + 44.0, tw, 18.0), Font::Small, t.t2, Align::Left);
    }
    let mut bx = if beside { r.right() - 48.0 - bw } else { x + 18.0 };
    let by = if beside { y + (h - BTN_H) / 2.0 } else { r.bottom() - BTN_H - 16.0 };
    for (b, id) in &btns {
        let w = c.btn_w(b);
        button(app, c, rect(bx, by, w, BTN_H), b, *id);
        bx += w + 8.0;
    }
    if running.is_empty() {
        button(app, c, rect(r.right() - 38.0, y + 8.0, BTN_SMALL_H, BTN_SMALL_H), &Btn::round(&icons::CLOSE, parts::word(Word::Close)), Id::GotClose);
    }
    r.bottom() + GAP
}

/// Where files are dropped, or the text being written. Returns the y below.
fn paint_send(app: &mut App, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
    let t = app.theme.clone();
    if app.composing {
        let r = rect(x, y, w, 190.0);
        c.card(r);
        let title = tr("Text or link for your phone");
        c.text(title, rect(x + 18.0, y + 14.0, w - 36.0, 22.0), Font::Title, t.t1, Align::Left);
        let field = rect(x + 18.0, y + 44.0, w - 36.0, 88.0);
        c.field(field, title, true, St::default(), &"compose");
        let inner = field.inset_xy(12.0, 9.0);
        if !app.asks.is_empty() {
            // the field is a window of its own, over all that is drawn: it leaves its place to the question, with the
            // keyboard, and comes back with its text
            if let Some(text) = app.win.edit_text() {
                app.compose_kept = Some(text);
                app.win.edit_hide();
            }
        } else if app.compose_pending || app.compose_kept.is_some() {
            app.compose_pending = false;
            let text = app.compose_kept.take().unwrap_or_default();
            let bg = t.fill.over(t.card.over(t.bg));
            let st = EditStyle { fg: t.t1, bg, size: 14.0, select: None, placeholder: String::new(), password: false, multiline: true };
            app.win.edit_show(inner, &text, &st);
            app.win.edit_focus();
        } else {
            app.win.edit_place(inner);
        }
        let by = r.bottom() - BTN_H - 14.0;
        let left = button_left_of(app, c, (r.right() - 18.0, by), BTN_H, &Btn::new(tr("Send")).primary(), Id::ComposeSend);
        button_left_of(app, c, (left - 8.0, by), BTN_H, &Btn::new(tr("Cancel")), Id::ComposeCancel);
        c.text("Ctrl+Enter", rect(x + 18.0, by, 120.0, BTN_H), Font::Small, t.t3, Align::Left);
        return r.bottom() + GAP;
    }
    let (files, text) = (Btn::new(tr("Send files…")).primary(), Btn::new(tr("Send text…")));
    let bw = c.btn_w(&files) + c.btn_w(&text) + 8.0;
    let beside = w - bw - 40.0 - 76.0 > 170.0;
    let h = if beside { 88.0 } else { 88.0 + BTN_H + 8.0 };
    let r = rect(x, y, w, h);
    dashes(c, r, t.t4);
    disc(c, rect(x + 20.0, y + 22.0, 44.0, 44.0), &ARROW_UP, t.accent);
    let tx = x + 78.0;
    let tw = if beside { r.right() - 20.0 - bw - 12.0 - tx } else { r.right() - 20.0 - tx };
    c.text(tr("Drop files here"), rect(tx, y + 23.0, tw, 22.0), Font::Title, t.t1, Align::Left);
    c.text(tr("or paste copied files with Ctrl+V"), rect(tx, y + 45.0, tw, 20.0), Font::Small, t.t3, Align::Left);
    let by = if beside { y + (88.0 - BTN_H) / 2.0 } else { y + 82.0 };
    let fx = if beside { r.right() - 20.0 - bw } else { x + 20.0 };
    let fw = c.btn_w(&files);
    button(app, c, rect(fx, by, fw, BTN_H), &files, Id::SendFiles);
    let sw = c.btn_w(&text);
    button(app, c, rect(fx + fw + 8.0, by, sw, BTN_H), &text, Id::SendText);
    r.bottom() + GAP
}

/// A dashed edge: files can be dropped here.
fn dashes(c: &mut Canvas, r: Rect, ink: Color) {
    let (dash, step) = (7.0f32, 13.0);
    c.fill_round(r, parts::CARD_R, ink.fade(0.12));
    let mut x = r.x + 14.0;
    while x < r.right() - 14.0 {
        let w = dash.min(r.right() - 14.0 - x);
        c.fill_round(rect(x, r.y, w, 1.5), 0.75, ink);
        c.fill_round(rect(x, r.bottom() - 1.5, w, 1.5), 0.75, ink);
        x += step;
    }
    let mut y = r.y + 14.0;
    while y < r.bottom() - 14.0 {
        let h = dash.min(r.bottom() - 14.0 - y);
        c.fill_round(rect(r.x, y, 1.5, h), 0.75, ink);
        c.fill_round(rect(r.right() - 1.5, y, 1.5, h), 0.75, ink);
        y += step;
    }
}

fn entry_icon(e: &Entry) -> &'static Icon {
    match (e.kind, e.dir) {
        (Kind::Link, _) => &LINK,
        (Kind::Text, _) => &TEXT,
        (Kind::File, Dir::In) => &ARROW_DOWN,
        (Kind::File, Dir::Out) => &ARROW_UP,
    }
}

/// The line under an entry's name, and its color.
fn entry_sub(e: &Entry, waiting: bool, t: &plume_ui::Theme) -> (String, Color) {
    let size = size_words(e.size);
    let at = when(e.at);
    match (e.dir, e.state) {
        (_, State::Running) if waiting => (fill(tr("Waiting for {} to come back"), &[&e.device]), t.t2),
        (_, State::Running) => (format!("{} / {}", size_words(e.done), size), t.t2),
        (Dir::In, State::Failed) => (format!("{} · {}", tr("Failed"), fill(tr("from {}"), &[&e.device])), t.red),
        (Dir::In, _) if e.kind == Kind::File => (format!("{size} · {} · {at}", fill(tr("from {}"), &[&e.device])), t.t3),
        (Dir::In, _) => (format!("{} · {at}", fill(tr("from {}"), &[&e.device])), t.t3),
        (Dir::Out, State::Shared) => {
            let mut s = if e.kind == Kind::File { format!("{} · {size}", tr("Offered")) } else { tr("Offered").to_string() };
            if e.saves > 0 && !e.device.is_empty() {
                s = format!("{s} · {}", fill(tr("saved by {}"), &[&e.device]));
            }
            (s, t.accent)
        }
        (Dir::Out, _) => {
            let mut s = if e.kind == Kind::File { format!("{} · {size} · {at}", tr("Sent")) } else { format!("{} · {at}", tr("Sent")) };
            if e.saves > 0 && !e.device.is_empty() {
                s = format!("{s} · {}", fill(tr("saved by {}"), &[&e.device]));
            }
            (s, t.t3)
        }
    }
}

fn paint_history(app: &mut App, c: &mut Canvas, x: f32, y: f32, w: f32, view: Rect) -> f32 {
    let t = app.theme.clone();
    // (what is arriving is in its own card above; it joins the list when it is there)
    let arriving = |app: &App, e: &Entry| e.state == State::Running && app.got.as_ref().is_some_and(|g| g.ids.contains(&e.id));
    let rows: Vec<Entry> = app.history.iter().filter(|e| !arriving(app, e)).take(200).cloned().collect();
    let top = y;
    let mut y = c.group_title(x, y, w, tr("History"));
    if rows.is_empty() {
        let r = rect(x, y, w, (view.bottom() - y - 16.0).clamp(190.0, 300.0));
        c.empty(r, &INBOX, tr("Nothing yet"), tr("Files, text and links you send or receive show up here."));
        return r.bottom();
    }
    if rows.iter().any(|e| !matches!(e.state, State::Running | State::Shared)) {
        let b = Btn::new(tr("Clear")).tone(parts::Tone::Ghost);
        button_left_of(app, c, (x + w, top - 3.0), BTN_SMALL_H, &b, Id::ClearHistory);
    }
    c.card(rect(x, y, w, rows.len() as f32 * ROW_H + 12.0));
    y += 6.0;
    for e in &rows {
        let r = rect(x + 6.0, y, w - 12.0, ROW_H);
        y += ROW_H;
        if r.bottom() < view.y - ROW_H || r.y > view.bottom() + ROW_H {
            continue;
        }
        paint_row(app, c, r, e, &t);
    }
    y + 6.0
}

fn paint_row(app: &mut App, c: &mut Canvas, r: Rect, e: &Entry, t: &plume_ui::Theme) {
    let acts = app.row_acts(e.id);
    let id = match acts.first() {
        Some(RowAct::Open) => Id::Open(e.id),
        Some(RowAct::Copy) => Id::Copy(e.id),
        _ => Id::Row(e.id),
    };
    let name: String = if e.kind == Kind::File { e.name.clone() } else { e.name.lines().next().unwrap_or("").chars().take(200).collect() };
    // the whole line is under the pointer when one of its buttons is
    let mine = |h: Option<Id>| matches!(h, Some(Id::Row(i) | Id::Open(i) | Id::Copy(i) | Id::Folder(i) | Id::Stop(i) | Id::More(i)) if i == e.id);
    let open = app.menu.is_some_and(|m| m.of == MenuOf::Row(e.id));
    let over = mine(app.hover) || open;
    c.row(r, &name, St { hot: over, ..St::default() }, &id);
    app.hits.add(r, id);
    let ink = match (e.state, e.dir) {
        (State::Failed, _) => t.red,
        (_, Dir::In) => t.accent,
        _ => t.t2,
    };
    let ir = rect(r.x + 12.0, r.y + 9.0, 38.0, 38.0);
    match app.picture(e) {
        Some(p) => plate(app, c, ir, e.id, &p),
        None => disc(c, ir.centered(36.0, 36.0), entry_icon(e), ink),
    }
    // the second action is one click away under the pointer, the others in the menu
    let mut right = r.right() - 10.0;
    let by = r.y + (r.h - BTN_H) / 2.0;
    if !acts.is_empty() {
        right -= BTN_H;
        button(app, c, rect(right, by, BTN_H, BTN_H), &Btn::round(&icons::MORE, parts::word(Word::More)), Id::More(e.id));
    }
    if acts.contains(&RowAct::Folder) {
        right -= BTN_H + 2.0;
        button(app, c, rect(right, by, BTN_H, BTN_H), &Btn::round(&icons::FOLDER, tr("Show in folder")), Id::Folder(e.id));
    } else if acts.contains(&RowAct::Copy) && id != Id::Copy(e.id) {
        right -= BTN_H + 2.0;
        button(app, c, rect(right, by, BTN_H, BTN_H), &Btn::round(&icons::COPY, tr("Copy")), Id::Copy(e.id));
    }
    if e.state == State::Shared {
        right = button_left_of(app, c, (right - 8.0, r.y + (r.h - BTN_SMALL_H) / 2.0), BTN_SMALL_H, &Btn::new(tr("Stop")), Id::Stop(e.id));
    }
    let tx = ir.right() + 14.0;
    let tw = right - tx - 12.0;
    c.text(&name, rect(tx, r.y + 9.0, tw, 20.0), Font::BodyBold, t.t1, Align::Left);
    let (sub, sub_ink) = entry_sub(e, app.waiting.contains(&e.id), t);
    if e.state == State::Running {
        let k = if e.size > 0 { e.done as f32 / e.size as f32 } else { 0.0 };
        let bar = rect(tx, r.y + 35.0, (tw * 0.55).min(220.0), 6.0);
        c.progress(bar, k, &("row", e.id));
        c.text(&sub, rect(bar.right() + 12.0, r.y + 29.0, tw - bar.w - 12.0, 18.0), Font::Small, sub_ink, Align::Left);
    } else {
        let bg = if t.dark { Color::hex(0x242426) } else { Color::hex(0xffffff) };
        let sub_ink = if sub_ink == t.t3 || sub_ink == t.t2 { sub_ink } else { parts::readable(sub_ink, bg) };
        c.text(&sub, rect(tx, r.y + 29.0, tw, 18.0), Font::Small, sub_ink, Align::Left);
    }
}

/// The page of what is sent and received. `view`: where it shows. Returns the y of its end.
fn paint_home(app: &mut App, c: &mut Canvas, view: Rect, top: f32, wide: bool) -> f32 {
    let w = (view.w - 2.0 * PAGE_PAD).min(860.0);
    let x = view.x + (view.w - w) / 2.0;
    let mut y = top;
    if !wide {
        // a narrow window: what arrived first, then the code
        y = paint_arrival(app, c, x, y + 8.0, w);
        let cw = w.min(300.0);
        y = paint_connect(app, c, x + (w - cw) / 2.0, y, cw);
        y = paint_devices(app, c, x + (w - cw) / 2.0, y, cw) + 12.0;
    }
    y = c.page_title(x, y, w, tr("Send to your phone"), tr("Phones that are connected can save them."));
    if wide {
        y = paint_arrival(app, c, x, y, w);
    }
    y = paint_send(app, c, x, y, w);
    paint_history(app, c, x, y, w, view) + PAGE_PAD
}

/// A card with a paragraph.
fn words_card(c: &mut Canvas, x: f32, y: f32, w: f32, words: &str, ink: Color) -> f32 {
    let h = c.text_height(words, w - 36.0, Font::Body);
    c.card(rect(x, y, w, h + 32.0));
    c.text_block(words, rect(x + 18.0, y + 16.0, w - 36.0, h), Font::Body, ink);
    y + h + 32.0 + GAP
}

fn paint_settings(app: &mut App, c: &mut Canvas, view: Rect, top: f32) -> f32 {
    const ROW: f32 = 60.0;
    let t = app.theme.clone();
    let w = (view.w - 2.0 * PAGE_PAD).min(860.0);
    let x = view.x + (view.w - w) / 2.0;
    let wide = view.x > 0.0;
    if wide {
        // (in a narrow window, the way back is in the title bar)
        button(app, c, rect(x - 6.0, top, BTN_H, BTN_H), &Btn::round(&icons::BACK, tr("Back")), Id::Back);
    }
    let mut y = if wide { c.page_title(x + 34.0, top, w - 34.0, tr("Settings"), "") } else { c.page_title(x, top, w, tr("Settings"), "") };
    // what is received
    y = c.group_title(x, y, w, tr("Received"));
    let (change, open) = (Btn::new(tr("Change…")), Btn::new(tr("Open folder")));
    let (cw, ow) = (c.btn_w(&change), c.btn_w(&open));
    // (a narrow window: the buttons on a line of their own)
    let tight = w - 36.0 - cw - ow - 24.0 < 180.0;
    let folder = app.settings.folder.to_string_lossy().to_string();
    let card = c.rows_card(x, y, w, if tight { 4 } else { 3 }, ROW);
    let mut i = 0;
    let q = c.setting(card, i, ROW, tr("Received files"), &folder, if tight { 0.0 } else { cw + ow + 8.0 });
    let q = if tight {
        i += 1;
        rect(card.x + 18.0, card.y + ROW, cw + ow + 8.0, ROW)
    } else {
        q
    };
    let by = q.y + (ROW - BTN_H) / 2.0;
    button(app, c, rect(q.x, by, ow, BTN_H), &open, Id::OpenFolder);
    button(app, c, rect(q.x + ow + 8.0, by, cw, BTN_H), &change, Id::ChangeFolder);
    let switches = [
        (tr("Received text"), tr("Copy it to the clipboard"), app.settings.copy_text, Id::CopyTextSwitch),
        (tr("Received links"), tr("Open them in the browser"), app.settings.open_links, Id::OpenLinksSwitch),
    ];
    for (label, sub, on, id) in switches {
        i += 1;
        let q = c.setting(card, i, ROW, label, sub, parts::TOGGLE_W);
        c.toggle(q, sub, st(app, id).on(on), &id);
        app.hits.add(q, id);
    }
    y = card.bottom() + GAP;
    // the language in use by its own name; a press opens the list of them all
    let card = c.rows_card(x, y, w, 1, ROW);
    let name = lang_choices()[lang_index(&app.settings.lang)].1;
    let dw = c.drop_w(name);
    let q = c.setting(card, 0, ROW, tr("Language"), "", dw).centered(dw, BTN_H);
    let open = app.menu.is_some_and(|m| m.of == MenuOf::Lang);
    c.drop(q, tr("Language"), name, st(app, Id::LangOpen).on(open), &Id::LangOpen);
    app.hits.add(q, Id::LangOpen);
    y = card.bottom() + GAP;
    y = c.group_title(x, y, w, tr("Security"));
    y = words_card(c, x, y, w, tr("Phones need the code in the QR code, and your OK the first time. New code makes every phone scan again."), t.t2);
    y = c.group_title(x, y, w, tr("About"));
    let about = format!(
        "Plume Drop {}. {}",
        plume_update::VERSION,
        tr("Phones talk straight to this PC on your Wi-Fi. Nothing goes through the internet, no account.")
    );
    words_card(c, x, y, w, &about, t.t2) + PAGE_PAD - GAP
}

/// A device asks to connect.
fn paint_ask(app: &mut App, c: &mut Canvas, cx: &PaintCx) {
    let Some(a) = app.asks.first() else { return };
    let t = app.theme.clone();
    let title = fill(tr("{} wants to connect"), &[&a.name]);
    let sub = tr("Allow it to send files to this PC and to save what you share. It is asked only once per device.");
    let w = (cx.w - 48.0).min(440.0);
    let sub_h = c.text_height(sub, w - 48.0, Font::Body);
    let h = 28.0 + 56.0 + 16.0 + 26.0 + 8.0 + sub_h + 24.0 + 36.0 + 24.0;
    let r = c.sheet(cx.w, cx.h, w, h, &"ask");
    disc(c, rect(r.x + (w - 56.0) / 2.0, r.y + 28.0, 56.0, 56.0), &PHONE, t.accent);
    c.text(&title, rect(r.x + 24.0, r.y + 100.0, w - 48.0, 26.0), Font::Large, t.t1, Align::Center);
    c.text_block(sub, rect(r.x + 24.0, r.y + 134.0, w - 48.0, sub_h), Font::Body, t.t2);
    let bw = (w - 48.0 - 10.0) / 2.0;
    let by = r.bottom() - 60.0;
    button(app, c, rect(r.x + 24.0, by, bw, 36.0), &Btn::new(tr("Refuse")), Id::Refuse);
    button(app, c, rect(r.x + 24.0 + bw + 10.0, by, bw, 36.0), &Btn::new(tr("Allow")).primary(), Id::Allow);
}

/// The open menu, over everything: a click outside it closes it.
fn paint_menu(app: &mut App, c: &mut Canvas, cx: &PaintCx) {
    let Some(m) = app.menu else { return };
    app.hits.add(rect(0.0, 0.0, cx.w, cx.h), Id::MenuShut);
    let (items, ids): (Vec<MenuItem>, Vec<Id>) = match m.of {
        MenuOf::Lang => {
            let cur = lang_index(&app.settings.lang);
            lang_choices().iter().enumerate().map(|(k, l)| (MenuItem { ticked: k == cur, ..MenuItem::new(l.1) }, Id::Lang(k as u8))).unzip()
        }
        MenuOf::Row(id) => app
            .row_acts(id)
            .iter()
            .enumerate()
            .map(|(k, a)| {
                let icon = match a {
                    RowAct::Open => &OPEN,
                    RowAct::Folder => &icons::FOLDER,
                    RowAct::Copy => &icons::COPY,
                    RowAct::Again => &ARROW_UP,
                    RowAct::Stop => &icons::JUNK,
                    RowAct::Remove => &icons::TRASH,
                };
                (MenuItem { icon: Some(icon), ..MenuItem::new(app.act_label(id, *a)) }, Id::MenuItem(k as u8))
            })
            .unzip(),
    };
    // (a list too long to fit under its button nor over it: beside, as low as the window allows)
    let (mut at, mh) = (m.at, c.menu_size(&items).1);
    if at.y + mh > cx.h - 8.0 && at.y - mh < 8.0 {
        at.y = (cx.h - mh - 8.0).max(8.0);
    }
    for (r, id) in c.menu(at, (cx.w, cx.h), &items, m.hot, &ids).into_iter().zip(ids) {
        app.hits.add(r, id);
    }
}

pub fn paint(app: &mut App, c: &mut Canvas, cx: &mut PaintCx) {
    let t = app.theme.clone();
    c.skin(&t);
    app.hits.clear();
    for id in app.thumbs.next_image() {
        c.forget_image(pic_key(id));
    }
    c.clear(t.bg);
    let wide = cx.w >= WIDE;
    if wide {
        paint_pane(app, c, cx);
    } else {
        app.pane_h = 0.0;
    }
    let left = if wide { PANE_W } else { 0.0 };
    let pane = std::mem::take(&mut app.hits);
    let view = rect(left, TITLE_H, cx.w - left, cx.h - TITLE_H);
    app.view_h = view.h;
    app.scroll = app.scroll.clamp(0.0, app.max_scroll(view.h));
    let top = view.y - app.scroll.round();
    c.clip(view);
    let bottom = match app.view {
        View::Home => paint_home(app, c, view, top, wide),
        View::Settings => paint_settings(app, c, view, top),
    };
    c.unclip();
    app.content_h = bottom - top;
    clip_hits(app, view);
    for (r, id) in pane.iter() {
        app.hits.add(*r, *id);
    }
    if app.view != View::Home && app.composing {
        app.win.edit_hide();
    }
    let mut bar = st(app, Id::Scrollbar);
    bar.down |= app.drag.is_some();
    if let Some(r) = c.scroll_bar(view, app.content_h, app.scroll, bar, &Id::Scrollbar) {
        app.hits.add(r, Id::Scrollbar);
    }
    paint_head(app, c, cx, wide);
    paint_menu(app, c, cx);
    if let Some((text, _)) = app.toast.clone() {
        c.toast(cx.w, cx.h, None, &text, &"toast");
    }
    paint_ask(app, c, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, state: State) -> Entry {
        Entry {
            id: 1,
            dir: Dir::In,
            kind: Kind::File,
            name: name.into(),
            path: (state == State::Done).then(|| std::path::PathBuf::from(r"C:\x").join(name)),
            size: 2048,
            done: 0,
            state,
            device: "Pixel".into(),
            at: 1,
            saves: 0,
        }
    }

    /// The card of files that came one after the other, newest first: the buttons are those of the file they act on.
    #[test]
    fn a_received_program_is_not_opened_by_the_main_button() {
        let buttons = |all: &[Entry]| card_buttons(&all.iter().filter(|e| e.state == State::Done).collect::<Vec<_>>()).to_vec();
        let (setup, photo) = (file("setup.exe", State::Done), file("a.jpg", State::Done));
        let failed = file("b.jpg", State::Failed);
        assert_eq!(buttons(std::slice::from_ref(&setup)), [Id::GotFolder]);
        assert_eq!(buttons(&[failed.clone(), setup.clone()]), [Id::GotFolder]);
        assert_eq!(buttons(&[failed.clone(), photo.clone()]), [Id::GotOpen, Id::GotFolder]);
        assert_eq!(buttons(&[photo.clone(), setup]), [Id::GotFolder]);
        assert_eq!(buttons(&[failed]), []);
        assert_eq!(buttons(&[Entry { kind: Kind::Link, ..photo.clone() }]), [Id::GotOpen, Id::GotCopy]);
        assert_eq!(buttons(&[Entry { kind: Kind::Text, ..photo }]), [Id::GotCopy]);
    }

    #[test]
    fn the_card_says_copied_only_when_it_is() {
        let text = Entry { kind: Kind::Text, ..file("hello", State::Done) };
        assert_eq!(card_under(&text, true), tr("Text copied to the clipboard"));
        assert_eq!(card_under(&text, false), "");
        assert_eq!(card_under(&Entry { kind: Kind::Link, ..text }, false), "");
        assert!(!card_under(&file("a.jpg", State::Done), false).is_empty());
    }
}
