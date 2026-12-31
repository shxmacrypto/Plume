//! The frame of the window (sidebar with the pages and the drives' space, caption buttons), the Drives page, menus,
//! dialogs and messages. Every control is drawn by plume-ui's `parts`.

use super::{App, Bar, Hit, MenuAct, Modal, View};
use crate::{
    clean::{human, size_in},
    i18n::{fill, filled, tf, tr},
};
use plume_ui::{
    Align, Btn, Canvas, Font, PaintCx, Rect, St, icons,
    icons::Icon,
    parts::{self, MenuItem, PAGE_PAD, SIDEBAR_W, TITLE_H},
    pt, rect,
};
use windows::{
    Win32::Graphics::Imaging::{
        GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
        WICBitmapPaletteTypeMedianCut, WICDecodeMetadataCacheOnDemand,
    },
    core::Interface,
};

/// Plume Clean's own icons (16 × 16, round strokes like Plume's).
pub mod ic {
    use plume_ui::icons::{Icon, Part::*};

    macro_rules! icons {
        ($($id:ident = [$($part:expr),+ $(,)?];)+) => {
            $(pub const $id: Icon = Icon { name: concat!("clean_", stringify!($id)), vb: 16.0, parts: &[$($part),+] };)+
        };
    }

    icons! {
        MAP = [R(2.0, 2.5, 12.0, 11.0, 2.0), P("M7.5 2.5v11M7.5 8h6.5M10.8 8v5.5")];
        SPARKLE = [P("M8 2.5c.4 2.6 1.4 3.6 4 4-2.6.4-3.6 1.4-4 4-.4-2.6-1.4-3.6-4-4 2.6-.4 3.6-1.4 4-4z"), P("M12.5 10.5v3M11 12h3")];
        SHIELD = [P("M8 2 13 4v4c0 3-2.2 5.2-5 6-2.8-.8-5-3-5-6V4z")];
        DUP = [R(2.5, 4.5, 8.0, 9.0, 1.5), P("M5.5 4.5V3.5A1 1 0 0 1 6.5 2.5h6a1 1 0 0 1 1 1v8a1 1 0 0 1-1 1h-2")];
        CLOCK = [C(8.0, 8.0, 5.8), P("M8 4.8V8l2.2 1.6")];
        GLOBE = [C(8.0, 8.0, 5.8), P("M2.2 8h11.6M8 2.2c1.8 1.6 2.6 3.6 2.6 5.8S9.8 12.2 8 13.8C6.2 12.2 5.4 10.2 5.4 8S6.2 3.8 8 2.2z")];
        IMAGE = [R(2.0, 3.0, 12.0, 10.0, 2.0), C(6.0, 6.8, 1.2), P("m2.5 12 3.8-3.6 2.4 2.2 2-1.8 2.8 2.6")];
        BUG = [R(5.0, 5.0, 6.0, 8.5, 3.0), P("M6.2 5a1.8 1.8 0 0 1 3.6 0M2.5 9h2.5M11 9h2.5M3 5.5l2 1.3M13 5.5l-2 1.3M3 13l2-1.5M13 13l-2-1.5")];
        BOX = [P("M2.5 5 8 2.5 13.5 5v6L8 13.5 2.5 11z"), P("M2.5 5 8 7.5 13.5 5M8 7.5v6")];
        BIG = [P("M4 2h5l3 3v9H4z"), P("M6.5 11.5h3M8 7v4.5M6.5 8.5 8 7l1.5 1.5")];
        EMPTY = [P("M2 4.5A1.5 1.5 0 0 1 3.5 3h3l1.5 1.5h4.5A1.5 1.5 0 0 1 14 6v5.5a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 2 11.5z"), P("M6 9h4")];
        DOWN = [P("M8 2.5v8M4.5 7 8 10.5 11.5 7M3 13.5h10")];
    }
}

pub fn decode_png(wic: &IWICImagingFactory, bytes: &[u8], px: u32) -> Option<IWICBitmapSource> {
    unsafe {
        let stream = wic.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let dec = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let frame: IWICBitmapSource = dec.GetFrame(0).ok()?.cast().ok()?;
        let scaler = wic.CreateBitmapScaler().ok()?;
        scaler.Initialize(&frame, px, px, WICBitmapInterpolationModeFant).ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&scaler, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
        conv.cast().ok()
    }
}

/// Colors of the map's blocks, in turn.
pub const HUES: [u32; 8] = [0x84cc16, 0x60a5fa, 0xfbbf24, 0xf472b6, 0xa78bfa, 0x2dd4bf, 0xfb923c, 0x94a3b8];

/// The height of a row of the Drives page.
const ROW: f32 = 76.0;

impl App {
    pub fn hovered(&self, h: &Hit) -> bool {
        self.hover.as_ref() == Some(h)
    }

    /// How a control is now, for the kit.
    pub fn st(&self, hit: &Hit) -> St {
        St::of(hit, self.hover.as_ref(), self.pressed.as_ref())
    }

    /// Registers a click, cut to the list being drawn (a row under a title does not answer there).
    pub fn hit(&mut self, r: Rect, hit: Hit) {
        let q = self.sight.map_or(r, |s| r.intersect(&s));
        if !q.is_empty() {
            self.hits.add(q, hit);
        } else if cfg!(feature = "test-hook") {
            // (a test script clicks by name, wherever the page is scrolled)
            self.hits.add(r, hit);
        }
    }

    pub fn button(&mut self, c: &mut Canvas, r: Rect, b: &Btn, off: bool, hit: Hit) {
        c.btn(r, b, self.st(&hit).off(off), &hit);
        if !off {
            self.hit(r, hit);
        }
    }

    /// A button that ends at `right`, in the middle of the band `y`, `h`. Returns its left edge.
    #[allow(clippy::too_many_arguments)]
    pub fn button_left_of(&mut self, c: &mut Canvas, right: f32, y: f32, h: f32, b: &Btn, off: bool, hit: Hit) -> f32 {
        let w = c.btn_w(b);
        self.button(c, rect(right - w, y + (h - parts::BTN_H) / 2.0, w, parts::BTN_H), b, off, hit);
        right - w
    }

    /// The scroll bar of a list `content` high, scrolled by `top`.
    pub fn bar(&mut self, c: &mut Canvas, area: Rect, content: f32, top: f32, which: Bar) {
        let hit = Hit::Bar(which);
        let mut st = self.st(&hit);
        st.down |= self.drag_bar.is_some_and(|d| d.0 == which);
        if let Some(r) = c.scroll_bar(area, content, top, st, &hit) {
            self.bar_k = content / area.h.max(1.0);
            self.hits.add(r, hit);
        }
    }

    /// Nothing to show yet: an icon, a title, one line, and the button that starts something.
    pub fn empty_state(&mut self, c: &mut Canvas, area: Rect, icon: &Icon, title: &str, line: &str, button: Option<(&str, Hit)>) {
        let y = c.empty(area, icon, title, line);
        if let Some((label, hit)) = button {
            let b = Btn::new(label).primary();
            let w = c.btn_w(&b);
            self.button(c, rect(area.x + (area.w - w) / 2.0, y, w, parts::BTN_H), &b, false, hit);
        }
    }

    pub fn paint_all(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        let p = self.pal.clone();
        c.skin(&p.skin);
        self.hits.clear();
        self.sight = None;
        c.clear(p.bg);
        let (w, h) = (cx.w, cx.h);
        let page = rect(SIDEBAR_W, 0.0, w - SIDEBAR_W, h);
        match self.view {
            View::Drives => self.paint_drives(c, page),
            View::Map => self.paint_map(c, page),
            View::Cleanup => self.paint_cleanup(c, page),
            View::Settings => self.paint_settings(c, page),
        }
        self.paint_sidebar(c, h, cx.active);
        let ids = [Hit::Min, Hit::Max, Hit::Close];
        let hot = ids.iter().position(|h| self.hovered(h) || self.pressed.as_ref() == Some(h));
        for (r, id) in c.window_buttons(w, cx.maximized, cx.active, hot, &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
        self.paint_menu(c, w, h);
        self.paint_modal(c, w, h);
        if let Some((text, _)) = self.toast.clone() {
            let r = c.toast(w, h, None, &text, &Hit::Toast);
            self.hits.add(r, Hit::Toast);
        }
    }

    fn paint_sidebar(&mut self, c: &mut Canvas, h: f32, active: bool) {
        let p = self.pal.clone();
        c.sidebar(h);
        let wic = self.wic.clone();
        c.app_name(18.0, SIDEBAR_W - 30.0, "Plume Clean", active, 1, || decode_png(&wic, crate::LOGO, 64));
        let mut y = TITLE_H + 14.0;
        let tabs: [(View, &Icon, &str); 3] =
            [(View::Drives, &icons::DRIVE, tr("Drives")), (View::Map, &ic::MAP, tr("Map")), (View::Cleanup, &ic::SPARKLE, tr("Cleanup"))];
        for (v, icon, label) in tabs {
            self.nav_row(c, y, icon, label, v);
            y += parts::NAV_H + 4.0;
        }
        self.nav_row(c, h - parts::NAV_H - 14.0, &icons::GEAR, tr("Settings"), View::Settings);
        // the free space of the drives, always in sight
        y += 12.0;
        c.hline(24.0, y, SIDEBAR_W - 48.0, p.line);
        y += 14.0;
        for (i, d) in self.drives.clone().iter().filter(|d| d.is_drive()).take(4).enumerate() {
            if y + 56.0 > h - parts::NAV_H - 24.0 {
                break;
            }
            c.text(&d.title(), rect(24.0, y, SIDEBAR_W - 48.0, 20.0), Font::Small, p.t2, Align::Left);
            self.space_bar(c, rect(24.0, y + 23.0, SIDEBAR_W - 48.0, 6.0), d.used_part(), 0.0, &("side", i));
            let free = fill(tf("{free} free", "{free} libres"), &[&human(d.free)]);
            c.text(&free, rect(24.0, y + 32.0, SIDEBAR_W - 48.0, 20.0), Font::Small, p.t3, Align::Left);
            y += 62.0;
        }
    }

    fn nav_row(&mut self, c: &mut Canvas, y: f32, icon: &Icon, label: &str, v: View) {
        let r = rect(10.0, y, SIDEBAR_W - 20.0, parts::NAV_H);
        let hit = Hit::Tab(v);
        c.nav(r, icon, label, "", self.st(&hit).on(self.view == v), &hit);
        self.hits.add(r, hit);
    }

    /// A drive's space: what is used, and at its end what a cleanup would give back (`freed`, a part of the drive).
    pub fn space_bar(&mut self, c: &mut Canvas, r: Rect, used: f32, freed: f32, id: &impl std::fmt::Debug) {
        let p = self.pal.clone();
        let used = c.ease(id, 0, used.clamp(0.0, 1.0), 0.5);
        let freed = c.ease(id, 1, freed.clamp(0.0, 1.0), 0.35).min(used);
        let rad = r.h / 2.0;
        c.fill_round(r, rad, p.fill2);
        let full = (r.w * used).max(r.h);
        let ink = if freed > 0.0 {
            p.t3
        } else if used > 0.95 {
            p.red
        } else if used > 0.85 {
            p.warn
        } else {
            p.accent
        };
        c.fill_round(rect(r.x, r.y, full, r.h), rad, ink);
        if freed > 0.0 {
            // (never too thin to be seen)
            let fw = (r.w * freed).max(6.0);
            c.fill_round(rect(r.x + full - fw, r.y, fw, r.h), rad, p.accent);
        }
    }

    fn paint_drives(&mut self, c: &mut Canvas, page: Rect) {
        let p = self.pal.clone();
        let x = page.x + PAGE_PAD;
        let w = (page.w - 2.0 * PAGE_PAD).min(1080.0);
        let mut y = c.page_title(x, TITLE_H, w - 120.0, tr("Your drives"), tr("Pick a drive to see what fills it. Nothing is changed by a scan."));
        let drives = self.drives.clone();
        let rows = drives.len() + 1;
        let row_h = ROW.min((page.h - y - 100.0) / rows as f32).max(52.0);
        let card = c.rows_card(x, y, w, rows, row_h);
        for (i, d) in drives.iter().enumerate() {
            let r = rect(card.x + 18.0, card.y + i as f32 * row_h, card.w - 36.0, row_h);
            let icon = if d.is_drive() { &icons::DRIVE } else { &icons::FOLDER };
            c.icon(icon, rect(r.x, r.y + (row_h - 20.0) / 2.0, 20.0, 20.0), p.t2);
            let scanning_this = self.scanning.is_some() && self.target.as_deref() == Some(d.root.as_path());
            let label = if scanning_this { tr("Scanning…") } else { tr("Scan") };
            let name = format!("{label}: {}", d.title());
            let bx = self.button_left_of(c, r.right(), r.y, r.h, &Btn::new(label).named(&name).primary(), scanning_this, Hit::ScanDrive(i));
            let (tx, tw) = (r.x + 36.0, (w * 0.28).max(150.0));
            let cy = r.y + r.h / 2.0;
            c.text(&d.title(), rect(tx, cy - 20.0, tw, 20.0), Font::BodyBold, p.t1, Align::Left);
            let line = filled("{free} free of {total}", &[&human(d.free), &human(d.total)]);
            c.text(&line, rect(tx, cy, tw, 18.0), Font::Small, p.t3, Align::Left);
            let bar = rect(tx + tw + 16.0, cy - 4.0, bx - 24.0 - 52.0 - (tx + tw + 16.0), 8.0);
            self.space_bar(c, bar, d.used_part(), 0.0, &("drive", i));
            let part = format!("{:.0} %", d.used_part() * 100.0);
            c.text(&part, rect(bar.right() + 8.0, cy - 10.0, 44.0, 20.0), Font::SmallBold, p.t2, Align::Right);
        }
        // a folder
        let r = rect(card.x + 18.0, card.y + drives.len() as f32 * row_h, card.w - 36.0, row_h);
        c.icon(&icons::FOLDER, rect(r.x, r.y + (row_h - 20.0) / 2.0, 20.0, 20.0), p.t2);
        let bx = self.button_left_of(c, r.right(), r.y, r.h, &Btn::new(tr("Choose a folder…")), false, Hit::ScanFolder);
        let cy = r.y + r.h / 2.0;
        c.text(tr("A folder"), rect(r.x + 36.0, cy - 20.0, bx - r.x - 52.0, 20.0), Font::BodyBold, p.t1, Align::Left);
        c.text(tr("Scan only one folder, faster."), rect(r.x + 36.0, cy, bx - r.x - 52.0, 18.0), Font::Small, p.t3, Align::Left);
        y = card.bottom() + 12.0;
        if let Some(t) = self.tree.clone() {
            let card = c.rows_card(x, y, w, 1, 56.0);
            let b = Btn::new(tr("Open the map")).icon(&ic::MAP);
            let bx = self.button_left_of(c, card.right() - 18.0, card.y, 56.0, &b, false, Hit::OpenMap);
            let s = filled("Last scan: {path}, {size}", &[&t.root.to_string_lossy(), &human(t.node(0).size)]);
            c.text(&s, rect(card.x + 18.0, card.y, bx - card.x - 34.0, 56.0), Font::Body, p.t1, Align::Left);
        }
    }

    fn paint_menu(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some(menu) = &self.menu else { return };
        let items: Vec<MenuItem> = menu
            .items
            .iter()
            .enumerate()
            .map(|(i, (label, act))| {
                let icon = match act {
                    MenuAct::Enter(_) => Some(&icons::FORWARD),
                    MenuAct::Open(_) => Some(&icons::FILE),
                    MenuAct::Explorer(_) => Some(&icons::FOLDER),
                    MenuAct::Copy(_) => Some(&icons::COPY),
                    MenuAct::Fex(_) => Some(&icons::VIEW_LIST),
                    MenuAct::Bin(_) => Some(&icons::TRASH),
                    MenuAct::Never(_) => Some(&ic::SHIELD),
                    MenuAct::Again(_) => Some(&ic::SPARKLE),
                    MenuAct::Lang(_) => None,
                };
                MenuItem { icon, ticked: menu.checked == Some(i), ..MenuItem::new(label) }
            })
            .collect();
        let ids: Vec<Hit> = (0..items.len()).map(Hit::MenuItem).collect();
        for (r, id) in c.menu(pt(menu.x, menu.y), (w, h), &items, menu.hi, &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
    }

    fn paint_modal(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some(modal) = self.modal.clone() else { return };
        let p = self.pal.clone();
        // everything under the dialog stops answering
        self.hits.clear();
        let veil = c.veil(w, h, &"modal");
        let (title, lines, ok) = match modal {
            Modal::Confirm => {
                let lines = crate::clean::confirm_lines(&self.sugg, self.goes());
                (tr("Clean now?").to_string(), lines, tr("Clean"))
            }
            Modal::Elevate => (
                tr("Restart as administrator?").to_string(),
                vec![
                    tr("Windows' own files can only be cleaned with administrator rights.").to_string(),
                    tr("Plume Clean closes and opens again; Windows asks you first.").to_string(),
                ],
                tr("Restart"),
            ),
            Modal::Bin(what) => {
                let name = what.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let weight = if what.path.is_dir() { size_in(what.size, what.files) } else { human(what.size) };
                let mut lines = vec![name, weight, String::new()];
                if self.places.sandbox.is_some() {
                    lines.push(tr("Test mode: files in the test folder are removed for good.").to_string());
                } else {
                    lines.push(tr("You can get it back from the Recycle Bin. Its space is free once you empty it.").to_string());
                }
                if crate::clean::programs_data(&what.path, &self.places) {
                    lines.push(tr("Programs keep their settings and data here: one of them may lose its own.").to_string());
                }
                if crate::clean::synced(&what.path) {
                    lines.push(tr("OneDrive also removes it from your other devices.").to_string());
                }
                (tr("Send to the Recycle Bin?").to_string(), lines, tr("Send"))
            }
        };
        let mw = (w - 80.0).min(560.0);
        let tw = mw - 48.0;
        // (a long sentence wraps: what goes for good is said in full)
        let hs: Vec<f32> = lines.iter().map(|l| if l.is_empty() { 10.0 } else { c.text_height(l, tw, Font::Body) + 5.0 }).collect();
        let mh = 24.0 + 28.0 + 12.0 + hs.iter().sum::<f32>() + 18.0 + parts::BTN_H + 24.0;
        let b = c.sheet_at(rect(((w - mw) / 2.0).round(), ((h - mh) / 2.0).max(12.0).round(), mw, mh), veil);
        c.text(&title, rect(b.x + 24.0, b.y + 24.0, tw, 28.0), Font::Large, p.t1, Align::Left);
        let mut ly = b.y + 64.0;
        for (l, lh) in lines.iter().zip(hs) {
            c.text_block(l, rect(b.x + 24.0, ly, tw, lh), Font::Body, p.t2);
            ly += lh;
        }
        let by = b.bottom() - 24.0 - parts::BTN_H;
        let bx = self.button_left_of(c, b.right() - 24.0, by, parts::BTN_H, &Btn::new(ok).primary(), false, Hit::ModalOk);
        self.button_left_of(c, bx - 10.0, by, parts::BTN_H, &Btn::new(tr("Cancel")), false, Hit::ModalCancel);
    }
}
