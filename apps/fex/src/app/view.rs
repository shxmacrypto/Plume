//! Le dessin de la fenêtre : onglets, barre d'outils, barre latérale, liste, barre d'état.
//! Tout est redessiné à chaque image à partir de l'état ; les zones cliquables sont inscrites au passage.

use super::{
    App, Col, Drag, EditKind, Id, LIST_TOP, Lay, NavKind, PAD, ROW_H, Sec, m, mark,
    model::{Item, Load, Location},
    side::{NAV_TOP, cat_color},
};
use crate::ui::{
    Align, Btn, Canvas, Color, Font, PaintCx, Rect, Role, St, Theme, icons,
    icons::Icon,
    parts::{self, Word, word},
    pt, rect,
};
use fex_core::{
    SortKey,
    query::{Kind, Options},
};
use std::path::PathBuf;

/// Nom affiché d'un élément : sans extension si Windows est réglé pour les masquer.
pub fn display_name(it: &Item, hide_ext: bool) -> &str {
    if hide_ext && !it.is_dir() && it.drive.is_none() {
        let ext = it.ext();
        if !ext.is_empty() && ext.len() <= 10 {
            return &it.name[..it.name.len() - ext.len() - 1];
        }
    }
    &it.name
}

/// Un chemin trop long pour sa colonne garde sa fin, la partie utile : « …\Projets\Plume\src ».
fn fit_start<'a>(c: &mut Canvas, text: &'a str, max_w: f32) -> std::borrow::Cow<'a, str> {
    if c.text_width(text, Font::Body) <= max_w {
        return text.into();
    }
    let mut rest = text;
    while let Some(i) = rest.find('\\') {
        rest = &rest[i + 1..];
        let short = format!("…\\{rest}");
        if !rest.contains('\\') || c.text_width(&short, Font::Body) <= max_w {
            return short.into();
        }
    }
    text.into()
}

/// Une icône vide : les lignes de la barre latérale portent celles de Windows, dessinées par-dessus.
const NO_ICON: Icon = Icon { name: "fex_none", vb: 16.0, parts: &[] };
/// Un œil : le coup d'œil et le volet d'aperçu.
pub const I_PANE: Icon = Icon { name: "fex_pane", vb: 16.0, parts: &[icons::Part::R(2.0, 2.5, 12.0, 11.0, 2.0), icons::Part::P("M10 2.5v11")] };
pub const I_EYE: Icon =
    Icon { name: "fex_eye", vb: 16.0, parts: &[icons::Part::P("M1.5 8S4 3.8 8 3.8 14.5 8 14.5 8 12 12.2 8 12.2 1.5 8 1.5 8z"), icons::Part::C(8.0, 8.0, 1.9)] };

/// L'icône d'un lieu : onglets, champ d'adresse, état vide.
pub fn loc_icon(loc: &Location) -> &'static Icon {
    match loc {
        Location::ThisPc => &icons::PC,
        Location::Search { .. } => &icons::SEARCH,
        Location::Remote { .. } => &icons::SERVER,
        Location::Path(p) if p.parent().is_none() => &icons::DRIVE,
        Location::Path(_) => &icons::FOLDER,
    }
}

fn millis(ms: f32) -> String {
    if ms < 10.0 { format!("{ms:.1} ms") } else { format!("{ms:.0} ms") }
}

impl App {
    /// L'état d'une zone, pour les contrôles du kit.
    pub(super) fn st(&self, id: Id) -> St {
        St::of(&id, self.hover.as_ref(), self.pressed.as_ref())
    }

    /// Un bouton du kit ; désactivé (`off`), il ne reçoit pas les clics.
    pub(super) fn button(&mut self, c: &mut Canvas, r: Rect, b: &Btn, st: St, id: Id) {
        c.btn(r, b, st, &id);
        if !st.off {
            self.hits.add(r, id);
        }
    }

    pub(super) fn paint_all(&mut self, c: &mut Canvas, cx: &mut PaintCx, dt: f32) {
        self.active = cx.active;
        self.hits.clear();
        self.layout(cx.w, cx.h);
        let t = self.theme.clone();
        c.skin(&t);
        c.clear(t.bg);
        // dans l'ordre où Tab les parcourt : la barre d'outils, la barre latérale, la liste, l'aperçu
        self.paint_head(c, cx, &t);
        self.paint_nav(c, &t);
        self.paint_list(c, cx, &t, dt);
        if self.set.thumbs {
            self.paint_tiles(c, &t);
        }
        if self.lay.nav.w > 0.0 {
            // par-dessus la liste : le bord de la barre latérale se tire des deux côtés
            let nav = self.lay.nav;
            self.hits.add(rect(nav.right() - 3.0, nav.y, 6.0, nav.h), Id::NavSplit);
        }
        if self.lay.preview.w > 0.0 {
            let pane = self.lay.preview;
            self.paint_preview(c, &t, pane);
        }
        self.paint_status(c, cx, &t);
        self.paint_overlays(c, cx, &t);
        let renamed = self.rename_place();
        // le champ de saisie suit sa place quand la fenêtre change de taille
        let wanted = match &self.edit {
            Some(EditKind::Address) => Some(self.lay.addr_text),
            Some(EditKind::Search) => Some(self.lay.search_text),
            Some(EditKind::Password | EditKind::Names(_)) => self.sheet_text(),
            Some(EditKind::Category(ci)) => self.cat_edit_rect(*ci),
            Some(EditKind::Rename { .. }) => renamed,
            None => None,
        };
        if let Some(r) = wanted
            && r != self.edit_rect
        {
            self.edit_rect = r;
            self.win.edit_place(r);
            // (the frame around it is drawn with the list, before this)
            cx.animate = true;
        }
    }

    fn layout(&mut self, w: f32, h: f32) {
        let top = m::TITLE_H + m::BAR_H;
        let mut body = rect(0.0, top, w, (h - top - m::STATUS_H).max(0.0));
        let nav_w = if self.set.nav_open && w >= 520.0 { self.set.nav_w.min(w - 300.0).max(120.0) } else { 0.0 };
        let nav = body.cut_left(nav_w);
        // le volet d'aperçu prend la droite, quand la fenêtre est assez large
        let pw = if self.set.preview && w - nav_w >= 640.0 { ((w - nav_w) * 0.34).clamp(272.0, 480.0) } else { 0.0 };
        let preview = body.cut_right(pw);
        let mut list = body;
        let searching = matches!(self.tabs[self.cur].loc, Location::Search { .. });
        let scope = list.cut_top(if searching { 48.0 } else { 0.0 });
        let header = list.cut_top(if self.set.thumbs { 0.0 } else { m::HEADER_H });
        let status = rect(0.0, h - m::STATUS_H, w, m::STATUS_H);
        let fy = m::TITLE_H + (m::BAR_H - m::FIELD_H) / 2.0;
        let left = PAD + 4.0 * (m::NB_W + 2.0) + 6.0;
        // à droite du champ de recherche : aperçu, affichage, « … »
        let tools_x = w - PAD - 3.0 * m::NB_W - 4.0;
        let sw = if w >= 560.0 { (w * 0.26).clamp(170.0, 340.0) } else { 0.0 };
        let search = rect(tools_x - 6.0 - sw, fy, sw, m::FIELD_H);
        let addr = rect(left, fy, (search.x - 8.0 - left).max(60.0), m::FIELD_H);
        let rows = self.tabs[self.cur].rows() as f32;
        // en vignettes : des lignes de cases
        let (lines, lh) = if self.set.thumbs {
            let tile = self.tile();
            let cols = ((list.w - super::thumbs::GPAD - 16.0) / tile.w).floor().max(1.0);
            ((rows / cols).ceil(), tile.h)
        } else {
            (rows, ROW_H)
        };
        let max_scroll = (lines * lh + LIST_TOP + 10.0 - list.h).max(0.0);
        self.lay = Lay {
            w,
            preview,
            nav,
            header,
            list,
            status,
            addr,
            addr_text: rect(addr.x + 34.0, addr.y, (addr.w - 44.0).max(10.0), addr.h),
            search,
            search_text: rect(search.x + 32.0, search.y, (search.w - 58.0).max(10.0), search.h),
            thumb: self.lay.thumb,
            track: self.lay.track,
            max_scroll,
            scope,
        };
    }

    /// Les colonnes de la liste : (colonne, x, largeur). Les moins utiles disparaissent quand la place manque.
    pub(crate) fn columns(&self) -> Vec<(Col, f32, f32)> {
        let l = self.lay.list;
        let (x0, total) = (l.x + 6.0, (l.w - 20.0).max(0.0));
        let c = self.set.cols;
        let mut fixed: Vec<(Col, f32)> = match &self.tabs[self.cur].loc {
            Location::ThisPc => vec![(Col::Used, 210.0), (Col::Free, 110.0), (Col::Total, 110.0), (Col::Type, 150.0)],
            Location::Search { .. } => {
                let folder = if self.set.col_folder > 0.0 { self.set.col_folder } else { (total * 0.34).clamp(120.0, 460.0) };
                vec![(Col::Folder, folder), (Col::Date, c[0]), (Col::Size, c[2])]
            }
            Location::Path(_) | Location::Remote { .. } => vec![(Col::Date, c[0]), (Col::Type, c[1]), (Col::Size, c[2])],
        };
        for drop in [Col::Type, Col::Used, Col::Free, Col::Date, Col::Total, Col::Folder, Col::Size] {
            if total - fixed.iter().map(|f| f.1).sum::<f32>() >= 190.0 {
                break;
            }
            fixed.retain(|f| f.0 != drop);
        }
        let name_w = (total - fixed.iter().map(|f| f.1).sum::<f32>()).max(0.0);
        let mut out = vec![(Col::Name, x0, name_w)];
        let mut x = x0 + name_w;
        for (col, w) in fixed {
            out.push((col, x, w));
            x += w;
        }
        out
    }

    fn paint_list(&mut self, c: &mut Canvas, cx: &mut PaintCx, t: &Theme, dt: f32) {
        let (list, header, max) = (self.lay.list, self.lay.header, self.lay.max_scroll);
        let dragging = matches!(self.drag, Drag::Thumb { .. });
        {
            // défilement fluide vers la position demandée
            let tab = &mut self.tabs[self.cur];
            tab.target = tab.target.clamp(0.0, max);
            let d = tab.target - tab.scroll;
            if d.abs() > 0.5 && !dragging {
                tab.scroll += d * (1.0 - (-dt * 22.0).exp());
                cx.animate = true;
            } else {
                tab.scroll = tab.target;
            }
            tab.scroll = tab.scroll.clamp(0.0, max);
        }
        let cols = self.columns();
        let s = self.s;
        self.paint_scope(c, t);
        let tab = &self.tabs[self.cur];
        let searching = matches!(tab.loc, Location::Search { .. });
        let sortable = searching || matches!(tab.loc, Location::Path(_) | Location::Remote { .. });
        let (sort_key, sort_asc) = if searching { tab.search_sort } else { (tab.sort, tab.asc) };
        // recherche dans un dossier : les dossiers des résultats s'affichent à partir de celui-ci
        let base: Option<PathBuf> = match &tab.loc {
            Location::Search { from: Some(origin), .. } if !self.set.search_everywhere => origin.parent().map(|p| p.to_path_buf()),
            _ => None,
        };

        // ── en-tête des colonnes (pas en vignettes)
        let header_cols = if self.set.thumbs { vec![] } else { cols.clone() };
        for &(col, x, w) in &header_cols {
            let label = match col {
                Col::Name => s.col_name,
                Col::Date => s.col_date,
                Col::Type => s.col_type,
                Col::Size => s.col_size,
                Col::Total => s.col_total,
                Col::Free => s.col_free,
                Col::Folder => s.col_folder,
                Col::Used => s.col_used,
            };
            let key = match col {
                Col::Name => Some(SortKey::Name),
                Col::Date => Some(SortKey::Modified),
                Col::Type => Some(SortKey::Type),
                Col::Size => Some(SortKey::Size),
                Col::Folder => Some(SortKey::Path),
                _ => None,
            };
            let hot = sortable && self.hover == Some(Id::Header(col));
            let right = matches!(col, Col::Size | Col::Total | Col::Free);
            let sorted = sortable && key == Some(sort_key);
            let lw = c.text_width(label, Font::Small);
            let pad = if col == Col::Name { 8.0 } else { 10.0 };
            let tr = rect(x + pad, header.y, (w - pad - 10.0 - if sorted && right { 14.0 } else { 0.0 }).max(0.0), header.h);
            c.text(label, tr, Font::Small, if hot { t.t1 } else { t.t3 }, if right { Align::Right } else { Align::Left });
            if sorted {
                let ax = if right { x + w - 10.0 - 10.0 } else { (tr.x + lw + 5.0).min(x + w - 12.0) };
                c.icon(if sort_asc { &icons::SORT_UP } else { &icons::SORT_DOWN }, rect(ax, header.y + 10.0, 10.0, 10.0), t.t3);
            }
            if col != Col::Name {
                c.vline(x, header.y + 8.0, header.h - 16.0, t.sep);
            }
            if sortable && key.is_some() && !(searching && col == Col::Type) {
                let r = rect(x, header.y, w, header.h);
                c.note(r, Role::Button, label, St::default().on(sorted), &Id::Header(col));
                self.hits.add(r, Id::Header(col));
            }
        }
        // le bord gauche de chaque colonne réglable se tire (par-dessus les zones de clic des en-têtes)
        if sortable && !self.set.thumbs {
            for &(col, x, _) in cols.iter().filter(|c| c.0 != Col::Name) {
                self.hits.add(rect(x - 4.0, header.y, 8.0, header.h), Id::ColSplit(col));
            }
        }
        c.hline(header.x, header.bottom() - 1.0, header.w, t.sep);

        // ── lignes
        let rows = tab.rows();
        let scroll = c.snap(tab.scroll);
        let first = ((scroll - LIST_TOP) / ROW_H).floor().max(0.0) as usize;
        let last = (((scroll + list.h - LIST_TOP) / ROW_H).ceil().max(0.0) as usize).min(rows);
        // en vignettes, la grille est dessinée par `paint_tiles`
        let (first, last) = if self.set.thumbs { (0, 0) } else { (first, last) };
        let slow = matches!(tab.load, Load::Loading(since) if since.elapsed().as_millis() > 150);
        let dim = tab.stale && slow;
        let renaming = match &self.edit {
            Some(EditKind::Rename { tab: id, name, path, .. }) if *id == tab.id => Some((name.as_str(), path)),
            _ => None,
        };
        // la ligne où Tab s'arrête : celle qui a le clavier, sinon la première montrée
        let stop = tab.focus.filter(|f| (first..last).contains(f)).unwrap_or(first);
        // les mots cherchés sont marqués dans les noms ; les tailles, quand celles des dossiers sont là, ont leur barre
        let terms = if tab.filter.trim().is_empty() { vec![] } else { mark::terms(&tab.filter, if searching { &self.search_opts } else { &PLAIN }) };
        let biggest = if self.set.folder_sizes && matches!(tab.loc, Location::Path(_)) { tab.biggest() } else { 0 };
        self.first_row = first;
        self.name_right.clear();
        let mut ask: Vec<(String, PathBuf)> = vec![];
        c.clip(list);
        for r in first..last {
            let it = tab.item(r);
            let y = c.snap(list.y + LIST_TOP + r as f32 * ROW_H - scroll);
            let bg = rect(list.x + 6.0, y + 1.0, (list.w - 20.0).max(0.0), ROW_H - 2.0);
            let hot = self.hover == Some(Id::Row(r)) && !tab.stale;
            c.list_row(bg, &it.name, St::new(hot, false).on(it.sel), r == stop, &Id::Row(r));
            if self.keyboard && self.active && tab.focus == Some(r) {
                c.stroke_round(bg, parts::ROW_R, t.t3, 1.0);
            }
            if self.drop_hl == Some(Id::Row(r)) {
                c.fill_round(bg, parts::ROW_R, t.accent.fade(0.22));
                c.stroke_round(bg, parts::ROW_R, t.accent, 1.5);
            }
            let fade = if dim {
                0.4
            } else if it.is_hidden() {
                0.5
            } else {
                1.0
            };
            let (ext_icon, type_name) = self.icons.by_ext(it.ext(), it.is_dir());
            for &(col, x, w) in &cols {
                let cell = rect(x + 10.0, y, (w - 20.0).max(0.0), ROW_H);
                let dimmed = t.t2.fade(fade);
                match col {
                    Col::Name => {
                        let icon = if it.icon.get() >= 0 { it.icon.get() } else { ext_icon };
                        self.icons.draw(c, icon, rect(x + 8.0, y + (ROW_H - 16.0) / 2.0, 16.0, 16.0), fade, it.is_shortcut());
                        let name = display_name(it, self.set.hide_ext);
                        let (tx, tw) = (x + 32.0, (w - 40.0).max(0.0));
                        if !renaming.is_some_and(|(name, path)| name == it.name && (path.is_none() || *path == tab.path_of(r))) {
                            for q in mark::ranges(name, &terms) {
                                let a = c.text_width(&name[..q.start], Font::Body);
                                let b = c.text_width(&name[..q.end], Font::Body);
                                let r = rect(tx + a - 1.0, y + 6.0, b - a + 2.0, ROW_H - 12.0).intersect(&rect(tx - 1.0, y, tw, ROW_H));
                                c.fill_round(r, 3.0, t.accent.fade(if t.dark { 0.42 } else { 0.34 }));
                            }
                            c.text(name, rect(tx, y, tw, ROW_H), Font::Body, t.t1.fade(fade), Align::Left);
                        }
                        self.name_right.push(tx + c.text_width(name, Font::Body).min(tw));
                        if !it.asked.get() && it.wants_exact_icon() {
                            it.asked.set(true);
                            if let Some(p) = tab.path_of(r) {
                                ask.push((it.name.clone(), p));
                            }
                        }
                    }
                    Col::Date => c.text(&self.dates.get(it.mtime), cell, Font::Body, dimmed, Align::Left),
                    Col::Type => match &it.drive {
                        Some(d) => c.text(&d.type_name, cell, Font::Body, dimmed, Align::Left),
                        None => c.text(&type_name, cell, Font::Body, dimmed, Align::Left),
                    },
                    Col::Size => {
                        // un dossier n'a de taille que si l'index l'a calculée
                        if !it.is_dir() || it.sized {
                            // la part du plus gros élément du dossier, d'un coup d'œil
                            let part = if biggest > 0 { it.size as f32 / biggest as f32 } else { 0.0 };
                            if part > 0.004 {
                                let bw = (cell.w + 8.0) * part;
                                let bar = rect(cell.x - 4.0, y + 5.0, bw.max(3.0), ROW_H - 10.0);
                                c.fill_round(bar, 4.0, t.accent.fade(if t.dark { 0.22 } else { 0.2 } * fade));
                            }
                            c.text(&s.size(it.size), cell, Font::Body, dimmed, Align::Right);
                        }
                    }
                    Col::Total => {
                        if let Some(d) = &it.drive {
                            c.text(&s.size(d.total), cell, Font::Body, dimmed, Align::Right);
                        }
                    }
                    Col::Free => {
                        if let Some(d) = &it.drive {
                            c.text(&s.size(d.free), cell, Font::Body, dimmed, Align::Right);
                        }
                    }
                    Col::Used => {
                        if let Some(d) = it.drive.as_ref().filter(|d| d.total > 0) {
                            let part = d.total.saturating_sub(d.free) as f32 / d.total as f32;
                            let bar = rect(cell.x, y + ROW_H / 2.0 - 3.0, (cell.w - 46.0).max(20.0), 6.0);
                            c.fill_round(bar, 3.0, t.fill2);
                            c.fill_round(rect(bar.x, bar.y, (bar.w * part).max(6.0), bar.h), 3.0, usage_color(t, part));
                            c.text(&format!("{} %", (part * 100.0).round()), cell, Font::Small, dimmed, Align::Right);
                        }
                    }
                    Col::Folder => {
                        if let Some(f) = &it.folder {
                            let shown = base.as_ref().and_then(|b| f.strip_prefix(b).ok()).unwrap_or(f).display().to_string();
                            let fitted = fit_start(c, &shown, cell.w);
                            c.text(&fitted, cell, Font::Body, dimmed, Align::Left);
                        }
                    }
                }
            }
        }
        // un dépôt irait dans le dossier ouvert
        if self.drop_hl == Some(Id::List) {
            c.stroke_round(list.inset(3.0), 8.0, t.accent.fade(0.8), 1.5);
        }
        // cadre du champ de renommage (le champ lui-même est un contrôle de Windows posé par-dessus)
        if renaming.is_some() {
            let r = self.edit_rect;
            let frame = rect(r.x - 5.0, r.y - 1.0, r.w + 10.0, r.h + 2.0);
            c.fill_round(frame, 6.0, t.solid);
            c.stroke_round(frame, 6.0, t.accent, 1.5);
        }
        c.unclip();
        self.hits.add(list, Id::List);

        // ── barre de défilement, par-dessus la liste
        let content = list.h + max;
        let scroll = tab.scroll;
        let st = St::new(matches!(self.hover, Some(Id::Thumb | Id::Track)), dragging);
        (self.lay.track, self.lay.thumb) = match c.scroll_bar(list, content, scroll, st, &Id::Track) {
            Some(strip) => {
                // (la poignée telle que le kit la dessine)
                let h = (list.h * list.h / content).max(36.0);
                (strip, rect(strip.x, list.y + (list.h - h) * (scroll / max).clamp(0.0, 1.0), strip.w, h))
            }
            None => (Rect::default(), Rect::default()),
        };
        if self.lay.track.w > 0.0 {
            self.hits.add(self.lay.track, Id::Track);
            self.hits.add(self.lay.thumb, Id::Thumb);
        }
        let tab = &self.tabs[self.cur];
        if matches!(tab.load, Load::Loading(_)) {
            cx.animate = true;
        }
        let wait = slow && rows == 0;
        self.ask_icons(ask);
        if rows == 0 {
            self.paint_empty(c, t, list, wait);
        }
    }

    /// Une liste vide dit pourquoi, et propose ce qu'on peut y faire.
    fn paint_empty(&mut self, c: &mut Canvas, t: &Theme, list: Rect, wait: bool) {
        let s = self.s;
        let tab = &self.tabs[self.cur];
        let looking = !tab.filter.trim().is_empty() || matches!(tab.loc, Location::Search { .. });
        let icon = if looking { &icons::SEARCH } else { loc_icon(&tab.loc) };
        let mut buttons: Vec<(Btn, Id)> = vec![];
        let (title, words) = match &tab.load {
            Load::Failed(msg) => {
                buttons.push((Btn::new(s.refresh).icon(&icons::RELOAD), Id::EmptyRetry));
                match &tab.loc {
                    Location::Remote { server, .. } => (server.clone(), msg.clone()),
                    _ => (s.cant_open.trim_end_matches('.').to_string(), msg.trim_start_matches(s.cant_open).trim().to_string()),
                }
            }
            Load::Loading(_) => {
                if wait {
                    c.text(s.loading, rect(list.x, list.y + 36.0, list.w, 24.0), Font::Body, t.t3, Align::Center);
                }
                return;
            }
            Load::Ready if looking => {
                let words = match &tab.loc {
                    // des filtres cachent peut-être des résultats, ou c'est ailleurs que dans ce dossier
                    Location::Search { .. } if self.filtered() => {
                        buttons.push((Btn::new(s.clear_filters).primary(), Id::EmptyClear));
                        s.no_match_filtered.to_string()
                    }
                    Location::Search { from: Some(p), .. } if !self.set.search_everywhere => {
                        buttons.push((Btn::new(s.btn_everywhere).primary(), Id::EmptyAll));
                        s.fill(s.no_match_here, &[&self.label_of(p)])
                    }
                    _ => s.no_match.to_string(),
                };
                (s.nothing_found.to_string(), words)
            }
            Load::Ready => match &tab.loc {
                Location::Path(_) => {
                    buttons.push((Btn::new(s.new_folder).icon(&icons::PLUS), Id::EmptyNew));
                    buttons.push((Btn::new(s.paste).icon(&icons::COPY), Id::EmptyPaste));
                    (s.empty.trim_end_matches('.').to_string(), s.empty_hint.to_string())
                }
                _ => (s.empty.trim_end_matches('.').to_string(), String::new()),
            },
        };
        c.clip(list);
        // un peu au-dessus du milieu : c'est là qu'on regarde
        let area = rect(list.x + 16.0, list.y, (list.w - 32.0).max(0.0), list.h * 0.86);
        let y = c.empty(area, icon, &title, &words);
        let widths: Vec<f32> = buttons.iter().map(|(b, _)| c.btn_w(b)).collect();
        let mut x = area.x + (area.w - widths.iter().sum::<f32>() - 10.0 * buttons.len().saturating_sub(1) as f32) / 2.0;
        for ((b, id), w) in buttons.into_iter().zip(widths) {
            let st = self.st(id);
            self.button(c, rect(x, y, w, parts::BTN_H), &b, st, id);
            x += w + 10.0;
        }
        c.unclip();
    }

    /// Bandeau au-dessus des résultats de recherche : chercher dans le dossier de départ, ou partout ; les filtres.
    fn paint_scope(&mut self, c: &mut Canvas, t: &Theme) {
        let bar = self.lay.scope;
        if bar.h <= 0.0 {
            return;
        }
        let s = self.s;
        let Location::Search { from, .. } = &self.tabs[self.cur].loc else { return };
        // à droite : le type d'éléments gardé et les façons de comparer en cours ; un clic ouvre leur menu
        let o = self.search_opts;
        let mut filter = match o.kind {
            Kind::All => s.filter_all,
            Kind::Folders => s.kind_folder,
            Kind::Files(k) => s.kinds.get(k).copied().unwrap_or(s.filter_all),
        }
        .to_string();
        // la date et la taille choisies
        for (k, label) in [(self.search_date, self.date_labels()[self.search_date.min(6)]), (self.search_size, self.size_labels()[self.search_size.min(5)])] {
            if k > 0 {
                filter.push_str("  ·  ");
                filter.push_str(label);
            }
        }
        for (on, tag) in [(o.case, "Aa"), (o.word, "[ab]"), (o.path, "a\\b"), (o.regex, ".*"), (o.content, "{…}")] {
            if on {
                filter.push_str("  ");
                filter.push_str(tag);
            }
        }
        let filtered = self.filtered();
        let by = bar.y + (bar.h - parts::BTN_H) / 2.0;
        let fw = c.drop_w(&filter).min(bar.w * 0.5);
        let fr = rect(bar.right() - 14.0 - fw, by, fw, parts::BTN_H);
        // le dossier de départ, ou partout ; le nom du dossier cède la place qui manque
        let label_w = c.text_width(s.search_in_label, Font::Small);
        let here = from.as_ref().map(|p| self.label_of(p));
        let everywhere = self.set.search_everywhere || here.is_none();
        let mut x = bar.x + 16.0;
        let mut room = fr.x - 12.0 - x;
        if room > label_w + 220.0 {
            c.text(s.search_in_label, rect(x, bar.y, label_w + 4.0, bar.h), Font::Small, t.t3, Align::Left);
            x += label_w + 10.0;
            room -= label_w + 10.0;
        }
        let (labels, ids) = match &here {
            Some(h) => (vec![h.as_str(), s.everywhere], vec![Id::ScopeHere, Id::ScopeAll]),
            None => (vec![s.everywhere], vec![Id::ScopeAll]),
        };
        let r = rect(x, by, c.choices_w(&labels).min(room).max(60.0), parts::BTN_H);
        let hot = ids.iter().position(|i| self.hover == Some(*i));
        let chosen = if everywhere { ids.len() - 1 } else { 0 };
        for (q, id) in c.choices(r, &labels, chosen, hot, &ids).into_iter().zip(ids) {
            self.hits.add(q, id);
        }
        if filtered {
            c.fill_round(fr, fr.h / 2.0, t.accent.fade(if t.dark { 0.26 } else { 0.18 }));
        }
        c.drop(fr, s.filter_all, &filter, self.st(Id::Filter), &Id::Filter);
        self.hits.add(fr, Id::Filter);
    }

    fn paint_nav(&mut self, c: &mut Canvas, t: &Theme) {
        let nav = self.lay.nav;
        if nav.w <= 0.0 {
            return;
        }
        c.fill(nav, t.bg2);
        // le contenu peut dépasser : la barre défile (molette), sans aller plus loin que sa fin
        let content = self.nav_h + 2.0 * NAV_TOP;
        let max = (content - nav.h).max(0.0);
        self.nav_scroll = self.nav_scroll.clamp(0.0, max);
        self.hits.add(nav, Id::NavBlank);
        c.clip(nav);
        let cur = self.tabs[self.cur].loc.clone();
        let (dragged, nav_drop) = match &self.drag {
            Drag::NavMove { row, drop } => (Some(*row), drop.clone()),
            _ => (None, None),
        };
        let editing = match &self.edit {
            Some(EditKind::Category(ci)) => Some(*ci),
            _ => None,
        };
        for i in 0..self.nav_rows.len() {
            let Some(r) = self.nav_rect(i) else { continue };
            let row = &self.nav_rows[i];
            let id = Id::Nav(i);
            let hot = self.hover == Some(id) || dragged == Some(i);
            // (une ligne hors de la vue n'est que notée : Tab y va, et la barre défile)
            let seen = r.bottom() >= nav.y && r.y <= nav.bottom();
            match row.kind {
                // ── titre de section : « Récents » (se replie), « Catégories » (avec son « + »)
                NavKind::Section(sec) => {
                    if hot && sec == Sec::Recent {
                        c.fill_round(r, 10.0, t.hover);
                    }
                    c.text(&row.label, rect(r.x + 14.0, r.y, r.w - 48.0, r.h), Font::SmallBold, t.t3, Align::Left);
                    let br = rect(r.right() - 28.0, r.y + (r.h - 24.0) / 2.0, 24.0, 24.0);
                    if seen {
                        self.hits.add(r.intersect(&nav), id);
                    }
                    if sec == Sec::Recent {
                        c.icon(if self.set.recent_open { &icons::CHEVRON_DOWN } else { &icons::CHEVRON_RIGHT }, br.centered(12.0, 12.0), t.t3);
                        c.note(r, Role::Button, &row.label, St::default().on(self.set.recent_open), &id);
                    } else {
                        let b = Btn::round(&icons::PLUS, self.s.new_category);
                        let st = self.st(Id::NavAdd);
                        self.button(c, br, &b, st, Id::NavAdd);
                    }
                    continue;
                }
                // ── titre d'une catégorie : pastille de couleur, nom, nombre de dossiers une fois repliée, chevron
                NavKind::CatHeader(ci) => {
                    let Some(cat) = self.set.categories.get(ci) else { continue };
                    if hot {
                        c.fill_round(r, 10.0, t.hover);
                    }
                    let dot = rect(r.x + 14.0, r.y, 16.0, r.h).centered(10.0, 10.0);
                    match cat_color(cat.color) {
                        Some(col) => c.fill_round(dot, 5.0, col),
                        None => c.stroke_round(dot, 5.0, t.t3, 1.5),
                    }
                    let count = if cat.open || cat.folders.is_empty() { String::new() } else { cat.folders.len().to_string() };
                    let x = r.x + 38.0;
                    if editing != Some(ci) {
                        c.text(&cat.name, rect(x, r.y, (r.right() - x - 48.0).max(0.0), r.h), Font::BodyBold, t.t1, Align::Left);
                    } else {
                        let er = self.edit_rect;
                        let frame = rect(er.x - 5.0, er.y - 1.0, er.w + 10.0, er.h + 2.0);
                        c.fill_round(frame, 6.0, t.solid);
                        c.stroke_round(frame, 6.0, t.accent, 1.5);
                    }
                    c.text(&count, rect(r.right() - 52.0, r.y, 24.0, r.h), Font::SmallBold, t.t3, Align::Right);
                    let br = rect(r.right() - 28.0, r.y, 24.0, r.h);
                    c.icon(if cat.open { &icons::CHEVRON_DOWN } else { &icons::CHEVRON_RIGHT }, br.centered(12.0, 12.0), t.t3);
                    c.note(r, Role::Button, &cat.name, St::default().on(cat.open), &id);
                }
                // ── un dossier, un lecteur, un serveur
                _ => {
                    // un serveur est « ouvert » quel que soit le dossier où l'on s'y trouve
                    let selected = match (&row.loc, &cur) {
                        (Some(Location::Remote { server: a, .. }), Location::Remote { server: b, .. }) => a == b,
                        (Some(a), b) => a == b,
                        (None, _) => false,
                    };
                    let r = rect(r.x + row.indent, r.y, r.w - row.indent, r.h);
                    let fade = if row.dim { 0.45 } else { 1.0 };
                    let ir = rect(r.x + 14.0, r.y + (r.h - 16.0) / 2.0, 16.0, 16.0);
                    // les dossiers portent l'icône de Windows, le reste celle du kit
                    let icon = match &row.loc {
                        _ if row.icon >= 0 => &NO_ICON,
                        Some(Location::ThisPc) => &icons::PC,
                        Some(Location::Remote { .. }) => &icons::SERVER,
                        _ => &icons::FOLDER,
                    };
                    if row.dim {
                        // le dossier n'existe plus : en gris, son clic le dit
                        c.icon(icon, ir, t.t4);
                        c.text(&row.label, rect(r.x + 42.0, r.y, r.w - 54.0, r.h), Font::Body, t.t4, Align::Left);
                        c.note(r, Role::Button, &row.label, St::default(), &id);
                    } else {
                        c.nav(r, icon, &row.label, "", St::new(hot, self.pressed == Some(id)).on(selected), &id);
                    }
                    if row.icon >= 0 && seen {
                        self.icons.draw(c, row.icon, ir, fade, false);
                    }
                }
            }
            if self.drop_hl == Some(id) || nav_drop.as_ref().is_some_and(|d| d.into == Some(i)) {
                c.fill_round(r, 10.0, t.accent.fade(0.22));
                c.stroke_round(r, 10.0, t.accent, 1.5);
            }
            if seen {
                self.hits.add(r.intersect(&nav), id);
            }
        }
        // rangement en cours : le trait où la ligne tirée viendrait se placer
        if let Some(y) = nav_drop.and_then(|d| d.line) {
            c.fill_round(rect(nav.x + 10.0, y - 1.0, nav.w - 20.0, 2.0), 1.0, t.accent);
            c.fill_round(rect(nav.x + 6.0, y - 3.0, 6.0, 6.0), 3.0, t.accent);
        }
        // (un repère seulement : la barre latérale défile à la molette)
        if max > 0.0 && self.lay.nav.contains(self.mouse) {
            c.scroll_bar(rect(nav.x, nav.y, nav.w - 2.0, nav.h), content, self.nav_scroll, St::default(), &Id::NavBlank);
        }
        c.unclip();
        c.vline(nav.right() - 1.0, nav.y, nav.h, t.sep);
    }

    fn paint_status(&mut self, c: &mut Canvas, cx: &mut PaintCx, t: &Theme) {
        let st = self.lay.status;
        let s = self.s;
        c.fill(st, t.bg2);
        c.hline(st.x, st.y, st.w, t.sep);
        let tab = &self.tabs[self.cur];
        let searching = matches!(tab.loc, Location::Search { .. });
        // ── à gauche : combien d'éléments, puis ce qui est sélectionné
        let text = if tab.stale {
            s.loading.to_string()
        } else if searching {
            let n = if tab.total > tab.rows() {
                s.fill(s.results_shown, &[&s.num(tab.rows() as u64), &s.num(tab.total as u64)])
            } else {
                s.count(tab.rows() as u64, s.results)
            };
            if tab.load == Load::Ready { format!("{n}  ·  {}", millis(tab.took_ms)) } else { n }
        } else {
            s.count(tab.rows() as u64, s.item)
        };
        let mut x = st.x + 16.0;
        let tw = c.text_width(&text, Font::Small).min(st.w * 0.5);
        c.text(&text, rect(x, st.y, tw + 4.0, st.h), Font::Small, t.t2, Align::Left);
        x += tw + 16.0;
        if tab.sel_count > 0 && !tab.stale {
            let mut sel = s.count(tab.sel_count as u64, s.selected);
            if !tab.sel_dirs && tab.loc != Location::ThisPc {
                sel.push_str("  ·  ");
                sel.push_str(&s.size(tab.sel_size));
            }
            let sw = c.text_width(&sel, Font::SmallBold) + 20.0;
            let r = rect(x, st.y + (st.h - 22.0) / 2.0, sw.min((st.right() - x - 16.0).max(0.0)), 22.0);
            c.fill_round(r, 11.0, t.accent.fade(if t.dark { 0.2 } else { 0.14 }));
            c.text(&sel, r.inset_xy(10.0, 0.0), Font::SmallBold, t.t1, Align::Left);
            x += sw + 12.0;
        }
        // ── à droite : le travail en cours, sinon la place libre du disque
        let room = (st.right() - 16.0 - x).max(0.0);
        if let Some(run) = self.busy() {
            // un transfert : la part déjà faite (ou ce qui est arrivé, si la taille est inconnue), et une barre
            let (mut label, can_stop) = (run.label.clone(), run.stoppable && !run.work.stopping());
            let mut part = None;
            if can_stop {
                use std::sync::atomic::Ordering::Relaxed;
                let (done, total) = (run.work.done.load(Relaxed), run.work.total.load(Relaxed));
                if total > 0 {
                    let p = (done as f64 / total as f64).clamp(0.0, 1.0);
                    label = format!("{label}  ·  {} %  ({} / {})", (p * 100.0).round() as u32, s.size(done.min(total)), s.size(total));
                    part = Some(p as f32);
                } else if done > 0 {
                    label = format!("{label}  ·  {}", s.size(done));
                }
            }
            let mut right = st.right() - 16.0;
            if can_stop {
                right -= 22.0;
                let r = rect(right, st.y + (st.h - 22.0) / 2.0, 22.0, 22.0);
                let look = self.st(Id::StopWork);
                self.button(c, r, &Btn::round(&icons::CLOSE, s.btn_cancel), look, Id::StopWork);
                right -= 8.0;
                // (l'avancement se suit image par image)
                cx.animate = true;
            }
            if let Some(p) = part {
                right -= 140.0;
                c.progress(rect(right, st.y + (st.h - 6.0) / 2.0, 140.0, 6.0), p, &"transfer");
                right -= 12.0;
            }
            c.text(&label, rect(x, st.y, (right - x).max(0.0), st.h), Font::Small, t.t1, Align::Right);
        } else if !self.ix.is_ready() && !self.ix.sleeping() {
            // premier lancement : l'index des disques se construit
            let n = self.ix.progress.entries.load(std::sync::atomic::Ordering::Relaxed);
            if n > 0 {
                let text = format!("{}  {}", s.indexing, s.num(n));
                c.text(&text, rect(x, st.y, room, st.h), Font::Small, t.t3, Align::Right);
            }
        } else if let Location::Path(p) = &tab.loc
            && let Some(d) = self.drives.iter().find(|d| d.total > 0 && p.starts_with(&d.root))
        {
            let text = s.fill(s.free_of, &[&s.size(d.free), &s.size(d.total)]);
            let tw = c.text_width(&text, Font::Small);
            if room > tw + 90.0 {
                let bar = rect(st.right() - 16.0 - 64.0, st.y + (st.h - 6.0) / 2.0, 64.0, 6.0);
                let part = d.total.saturating_sub(d.free) as f32 / d.total as f32;
                c.fill_round(bar, 3.0, t.fill2);
                c.fill_round(rect(bar.x, bar.y, (bar.w * part).max(6.0), bar.h), 3.0, usage_color(t, part));
                c.text(&text, rect(bar.x - 12.0 - tw - 4.0, st.y, tw + 4.0, st.h), Font::Small, t.t3, Align::Right);
            }
        }
    }

    fn paint_head(&mut self, c: &mut Canvas, cx: &mut PaintCx, t: &Theme) {
        let (w, top) = (cx.w, m::TITLE_H + m::BAR_H);
        c.gradient_v(rect(0.0, 0.0, w, top), t.hdr1, t.hdr2);
        c.hline(0.0, top - 1.0, w, t.edge);

        // ── boutons de la fenêtre
        let ids = [Id::Min, Id::Max, Id::Close];
        let hot = ids.iter().position(|i| self.hover == Some(*i) || self.pressed == Some(*i));
        for (r, id) in c.window_buttons(w, cx.maximized, cx.active, hot, &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
        let mut cap_x = w - 3.0 * parts::CAPTION_W;

        // ── une version plus récente de la suite : le bouton qui met tout à jour (dans Plume Suite)
        if let Some(v) = self.update.clone() {
            let label = self.s.update_to.replace("{v}", &v);
            let b = Btn::new(&label).primary();
            let bw = c.btn_w(&b);
            let r = rect(cap_x - bw - 10.0, (m::TITLE_H - parts::BTN_SMALL_H) / 2.0, bw, parts::BTN_SMALL_H);
            let st = self.st(Id::Update);
            self.button(c, r, &b, st, Id::Update);
            cap_x = r.x - 6.0;
        }

        // ── onglets
        let n = self.tabs.len();
        let avail = (cap_x - 48.0 - PAD - m::NB_H - 8.0).max(m::TAB_MIN_W);
        let tw = ((avail - (n as f32 - 1.0) * 4.0) / n as f32).clamp(m::TAB_MIN_W, m::TAB_W);
        let ty = (m::TITLE_H - m::TAB_H) / 2.0;
        let titles: Vec<String> = self.tabs.iter().map(|tab| self.title_of(&tab.loc)).collect();
        self.tab_w = tw;
        // more tabs than room, even at their narrowest: the row scrolls, and follows the active tab when that one changes
        let step = tw + 4.0;
        let row = rect(PAD, 0.0, avail, m::TITLE_H);
        (self.tab_row, self.tab_max) = (row, (n as f32 * step - 4.0 - avail).max(0.0));
        let shown = (self.tabs[self.cur].id, self.cur, avail);
        if self.tab_shown != shown {
            self.tab_shown = shown;
            let left = self.cur as f32 * step;
            self.tab_scroll = self.tab_scroll.min(left).max(left + tw - avail);
        }
        self.tab_scroll = self.tab_scroll.clamp(0.0, self.tab_max);
        let from = PAD - self.tab_scroll;
        // un onglet tiré suit le pointeur, par-dessus les autres (dessiné en dernier), sans sortir de la rangée
        let dragged = match &self.drag {
            Drag::TabMove { id, grab } => self.tabs.iter().position(|t| t.id == *id).map(|i| (i, *grab)),
            _ => None,
        };
        let last_x = (from + (n as f32 - 1.0) * step).min(row.right() - tw);
        let order: Vec<usize> = (0..n).filter(|&i| dragged.is_none_or(|d| d.0 != i)).chain(dragged.map(|d| d.0)).collect();
        c.clip(row);
        for i in order {
            let title = &titles[i];
            let x = match dragged {
                Some((d, grab)) if d == i => (self.mouse.x - grab).clamp(PAD, last_x.max(PAD)),
                _ => from + i as f32 * step,
            };
            let r = rect(x, ty, tw, m::TAB_H);
            // (what the row shows of it: only that answers the pointer)
            let seen = r.intersect(&row);
            if seen.w <= 0.0 {
                continue;
            }
            let active = i == self.cur;
            let hot = matches!(self.hover, Some(Id::Tab(j) | Id::TabClose(j)) if j == i);
            let key = ("tab", self.tabs[i].id);
            let on = c.ease(&key, 0, active as u8 as f32, 0.13);
            let hov = c.ease(&key, 1, hot as u8 as f32, 0.13);
            c.fill_round(r, m::TAB_R, t.hover.fade(hov * (1.0 - on)).mix(t.fill2, on));
            c.stroke_round(r, m::TAB_R, t.ring.fade(on), 1.0);
            if self.drop_hl == Some(Id::Tab(i)) {
                c.stroke_round(r, m::TAB_R, t.accent, 1.5);
            }
            c.icon(loc_icon(&self.tabs[i].loc), rect(r.x + 10.0, r.y + (r.h - 16.0) / 2.0, 16.0, 16.0), if active { t.t1 } else { t.t3 });
            let show_close = (active || hot) && tw >= 96.0;
            let tr = rect(r.x + 34.0, r.y, (r.w - 34.0 - if show_close { 32.0 } else { 8.0 }).max(0.0), r.h);
            let col = match (active, cx.active) {
                (true, true) => t.t1,
                (true, false) | (false, true) => t.t2,
                (false, false) => t.t3,
            };
            let font = if active { Font::BodyBold } else { Font::Body };
            c.text(title, tr, font, col, Align::Left);
            // (le titre coupé se lit en entier dans l'infobulle)
            let st = St::default().on(active);
            if c.text_width(title, font) > tr.w {
                c.note_tip(r, Role::Tab, title, st, &Id::Tab(i))
            } else {
                c.note(r, Role::Tab, title, st, &Id::Tab(i))
            }
            self.hits.add(seen, Id::Tab(i));
            if show_close {
                let cr = rect(r.right() - 27.0, r.y + (r.h - 22.0) / 2.0, 22.0, 22.0);
                let hot = c.ease(&Id::TabClose(i), 0, (self.hover == Some(Id::TabClose(i))) as u8 as f32, 0.1);
                c.fill_round(cr, 11.0, t.fill2.fade(hot));
                c.icon(&icons::CLOSE, cr.centered(9.0, 9.0), t.t3.mix(t.t1, hot));
                c.note_tip(cr, Role::Button, self.s.close_tab, St::default(), &Id::TabClose(i));
                self.hits.add(cr.intersect(&row), Id::TabClose(i));
            }
        }
        c.unclip();
        let nb = rect((from + n as f32 * step + 2.0).min(row.right() + 6.0), ty, m::NB_H, m::NB_H);
        let st = self.st(Id::NewTab);
        self.button(c, nb, &Btn::round(&icons::PLUS, self.s.new_tab), st, Id::NewTab);

        // ── boutons de navigation
        let s = self.s;
        let by = m::TITLE_H + (m::BAR_H - m::NB_H) / 2.0;
        let tab = &self.tabs[self.cur];
        let up = tab.loc.parent().is_some();
        let (back, fwd) = (!tab.back.is_empty(), !tab.fwd.is_empty());
        let left = [
            (Id::Back, &icons::BACK, word(Word::Back), back),
            (Id::Forward, &icons::FORWARD, word(Word::Forward), fwd),
            (Id::Up, &icons::UP, s.go_up, up),
            (Id::Refresh, &icons::RELOAD, s.refresh, true),
        ];
        for (k, (id, ic, name, enabled)) in left.into_iter().enumerate() {
            let r = rect(PAD + k as f32 * (m::NB_W + 2.0), by, m::NB_W, m::NB_H);
            let st = self.st(id).off(!enabled);
            self.button(c, r, &Btn::round(ic, name), st, id);
        }

        // ── champ d'adresse : fil d'Ariane, ou saisie
        let a = self.lay.addr;
        let editing = self.edit == Some(EditKind::Address);
        let st = self.st(Id::Address);
        c.field(a, s.edit_address, editing, st, &Id::Address);
        self.hits.add(a, Id::Address);
        let loc = self.tabs[self.cur].loc.clone();
        c.icon(loc_icon(&loc), rect(a.x + 11.0, a.y + (a.h - 16.0) / 2.0, 16.0, 16.0), t.t2);
        self.crumbs.clear();
        if !editing {
            let mut parts: Vec<(String, Location)> = vec![(self.s.this_pc.to_string(), Location::ThisPc)];
            match &loc {
                Location::ThisPc => {}
                Location::Path(_) => parts.extend(loc.chain().into_iter().map(|p| (self.label_of(&p), Location::Path(p)))),
                Location::Search { .. } => parts.push((self.title_of(&loc), loc.clone())),
                // le serveur, puis chaque dossier du chemin
                Location::Remote { server, path } => {
                    parts.push((server.clone(), Location::Remote { server: server.clone(), path: "/".into() }));
                    let mut at = String::new();
                    for part in path.split('/').filter(|p| !p.is_empty()) {
                        at = format!("{at}/{part}");
                        parts.push((part.to_string(), Location::Remote { server: server.clone(), path: at.clone() }));
                    }
                }
            }
            // (le dernier est en gras : c'est là qu'on est)
            let n = parts.len();
            let font = |k: usize| if k + 1 == n { Font::BodyBold } else { Font::Body };
            let widths: Vec<f32> = parts.iter().enumerate().map(|(k, (label, _))| c.text_width(label, font(k)).min(220.0) + 14.0).collect();
            let avail = (a.w - 34.0 - 44.0).max(40.0);
            // trop long : les premiers éléments laissent la place à « … »
            let mut start = 0;
            let total =
                |from: usize| widths[from..].iter().sum::<f32>() + (widths.len() - from).saturating_sub(1) as f32 * 14.0 + if from > 0 { 34.0 } else { 0.0 };
            while start + 1 < parts.len() && total(start) > avail {
                start += 1;
            }
            let mut x = a.x + 32.0;
            let (cy, ch) = (a.y + 4.0, a.h - 8.0);
            if start > 0 {
                c.text("…", rect(x, cy, 20.0, ch), Font::Body, t.t3, Align::Center);
                c.icon(&icons::CHEVRON_RIGHT, rect(x + 22.0, a.y + (a.h - 10.0) / 2.0, 10.0, 10.0), t.t4);
                x += 34.0;
            }
            for k in start..parts.len() {
                let (label, target) = &parts[k];
                let wd = widths[k].min((a.right() - 10.0 - x).max(20.0));
                let r = rect(x, cy, wd, ch);
                let id = Id::Crumb(self.crumbs.len());
                let last = k + 1 == parts.len();
                let hot = c.ease(&id, 0, (self.hover == Some(id) || self.drop_hl == Some(id)) as u8 as f32, 0.1);
                c.fill_round(r, 7.0, t.fill2.fade(hot));
                c.text(label, r.inset_xy(7.0, 0.0), font(k), if last { t.t1 } else { t.t2.mix(t.t1, hot) }, Align::Left);
                c.note(r, Role::Button, label, St::default(), &id);
                self.hits.add(r, id);
                self.crumbs.push(target.clone());
                x += wd;
                if !last {
                    c.icon(&icons::CHEVRON_RIGHT, rect(x + 2.0, a.y + (a.h - 10.0) / 2.0, 10.0, 10.0), t.t4);
                    x += 14.0;
                }
            }
        }

        // ── champ de recherche
        let sr = self.lay.search;
        if sr.w > 0.0 {
            let searching = self.edit == Some(EditKind::Search);
            let hint = self.search_hint();
            let st = self.st(Id::Search);
            c.field(sr, &hint, searching, st, &Id::Search);
            self.hits.add(sr, Id::Search);
            c.icon(&icons::SEARCH, rect(sr.x + 11.0, sr.y + (sr.h - 14.0) / 2.0, 14.0, 14.0), t.t3);
            let filter = &self.tabs[self.cur].filter;
            if !searching {
                let (words, ink) = if filter.is_empty() { (&hint, t.t3) } else { (filter, t.t1) };
                c.text(words, self.lay.search_text, Font::Body, ink, Align::Left);
            }
            if !filter.is_empty() {
                let cr = rect(sr.right() - 28.0, sr.y + (sr.h - 24.0) / 2.0, 24.0, 24.0);
                let hot = c.ease(&Id::SearchClear, 0, (self.hover == Some(Id::SearchClear)) as u8 as f32, 0.1);
                c.fill_round(cr, 12.0, t.fill2.fade(hot));
                c.icon(&icons::CLOSE, cr.centered(9.0, 9.0), t.t3.mix(t.t1, hot));
                c.note_tip(cr, Role::Button, word(Word::Clear), St::default(), &Id::SearchClear);
                self.hits.add(cr, Id::SearchClear);
            }
        }

        // ── aperçu, affichage, « … »
        let right = [
            (Id::PaneBtn, &I_PANE, s.preview_pane, self.lay.preview.w > 0.0),
            (Id::ViewMenu, if self.set.thumbs { &icons::VIEW_GRID } else { &icons::VIEW_LIST }, s.view, false),
            (Id::More, &icons::MORE, word(Word::More), false),
        ];
        for (k, (id, ic, name, on)) in right.into_iter().enumerate() {
            let r = rect(w - PAD - (3 - k) as f32 * m::NB_W - (2 - k) as f32 * 2.0, by, m::NB_W, m::NB_H);
            let st = self.st(id).on(on);
            self.button(c, r, &Btn::round(ic, name), st, id);
        }

        // ── lecture en cours qui dure : filet animé sous la barre d'outils
        let working = match (self.busy(), &self.tabs[self.cur].load) {
            (Some(run), _) => Some(run.since),
            (None, Load::Loading(since)) if since.elapsed().as_millis() > 150 => Some(*since),
            _ => None,
        };
        if let Some(since) = working {
            let phase = (since.elapsed().as_secs_f32() * 0.9).fract();
            let bw = w * 0.3;
            c.fill(rect(-bw + (w + bw) * phase, top - 2.0, bw, 2.0), t.accent);
            cx.animate = true;
        }
    }

    fn paint_overlays(&mut self, c: &mut Canvas, cx: &mut PaintCx, t: &Theme) {
        if let Drag::Lasso { x0, y0, .. } = &self.drag {
            let l = self.lay.list;
            let a = pt(l.x + x0, l.y + y0 - self.tabs[self.cur].scroll);
            let b = self.mouse;
            let r = rect(a.x.min(b.x), a.y.min(b.y), (a.x - b.x).abs(), (a.y - b.y).abs()).intersect(&l);
            c.fill(r, t.accent.fade(0.16));
            c.stroke_round(r, 0.0, t.accent.fade(0.8), 1.0);
        }
        self.paint_panels(c, t);
        self.paint_drag_label(c, t);
        if self.quick {
            self.paint_quick(c, t, cx.w, cx.h);
        }
        self.paint_sheet(c, t);
        // le message passe par-dessus tout ; ce qui peut se défaire porte son bouton « Annuler »
        if let Some((text, _)) = self.toast.clone() {
            let h = self.lay.status.y + 14.0;
            if self.toast_undo {
                let (r, q) = c.toast_act(cx.w, h, None, &text, self.s.undo, self.st(Id::ToastUndo), &Id::Toast, &Id::ToastUndo);
                self.hits.add(r, Id::Toast);
                self.hits.add(q, Id::ToastUndo);
            } else {
                let r = c.toast(cx.w, h, None, &text, &Id::Toast);
                self.hits.add(r, Id::Toast);
            }
        }
    }
}

/// Un filtre simple sur le dossier (sans index) : les mots, sans autre façon de comparer.
const PLAIN: Options = Options { kind: Kind::All, case: false, word: false, path: false, regex: false, content: false };

/// Un disque presque plein se voit.
fn usage_color(t: &Theme, part: f32) -> Color {
    if part >= 0.95 {
        t.red
    } else if part >= 0.9 {
        t.orange
    } else {
        t.t3
    }
}
