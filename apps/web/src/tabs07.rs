// Plume 0.7 · Onglets : espaces de travail (#7), fermeture des onglets inactifs + archive (#8),
// écran partagé (#9), recherche dans les onglets (#10), coup d'œil (#11), sessions (#12), notes (#13),
// raccourcis personnalisables (palette, recherche, écran partagé, zen).
use super::*;

/// État propre à chaque fenêtre (échangé avec les autres fenêtres comme le reste de App).
#[derive(Default)]
pub struct WinX {
    /// espace affiché dans cette fenêtre (0 = Principal)
    pub space: u32,
    /// onglets des autres espaces : (espace, onglets, onglet actif)
    pub stash: Vec<(u32, Vec<Tab>, usize)>,
    pub split: Option<Split>,
    pub peek: Option<WebView>,
    pub peek_url: String,
    /// L'identifiant des protections du coup d'œil ouvert (`hook_tab`), comme celui d'un onglet.
    pub peek_id: u32,
    /// mode zen (#30) : barre et onglets cachés, ils réapparaissent au survol du haut
    pub zen: bool,
    /// une vidéo est en plein écran ; la fenêtre l'était-elle déjà avant (F11) ?
    pub page_fs: bool,
    pub fs_before: bool,
    /// zones du message (toast) affiché par-dessus la page ; vide : aucun
    pub tip: Vec<[f64; 4]>,
}

/// Écran partagé : `a` à gauche (ou en haut), `b` à droite (ou en bas).
#[derive(Clone, Copy)]
pub struct Split {
    pub a: u32,
    pub b: u32,
    pub ratio: f64,
}

/// Un raccourci personnalisé : (touche virtuelle, Ctrl, Maj, Alt, commande).
pub type Shortcut = (u32, bool, bool, bool, Cmd);

/// Raccourcis personnalisés (réglages *Key), consultés avant les raccourcis fixes.
pub static KEYS: RwLock<Vec<Shortcut>> = RwLock::new(Vec::new());

/// « Ctrl+Shift+A » → (touche virtuelle, Ctrl, Maj, Alt).
pub fn parse_combo(s: &str) -> Option<(u32, bool, bool, bool)> {
    let (mut c, mut sh, mut al, mut vk) = (false, false, false, 0u32);
    for p in s.split('+').map(str::trim) {
        match p.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => c = true,
            "shift" | "maj" => sh = true,
            "alt" => al = true,
            // (a letter or a digit is its own virtual key; the other characters are not)
            k if k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() => vk = k.to_ascii_uppercase().as_bytes()[0] as u32,
            k if k.starts_with('f') && k[1..].parse::<u32>().is_ok_and(|n| (1..=24).contains(&n)) => vk = 0x6F + k[1..].parse::<u32>().ok()?,
            "escape" | "esc" => vk = 0x1B,
            "space" | " " => vk = 0x20,
            "enter" => vk = 0x0D,
            "tab" => vk = 0x09,
            "arrowleft" => vk = 0x25,
            "arrowup" => vk = 0x26,
            "arrowright" => vk = 0x27,
            "arrowdown" => vk = 0x28,
            _ => return None,
        }
    }
    (vk != 0).then_some((vk, c, sh, al))
}

/// Les onglets d'une session qu'une session enregistrée par Plume peut contenir : http(s), fichier local, page de
/// Plume, page d'extension, page vide. Jamais un partage réseau (`file://serveur/…`) ni un autre schéma.
pub fn session_tabs_ok(tabs: Vec<Value>) -> Vec<Value> {
    tabs.into_iter()
        .filter(|t| {
            let u = t["u"].as_str().unwrap_or("").trim();
            let low = u.to_ascii_lowercase();
            crate::guard::may_open(u, crate::guard::Src::Drop) || low.starts_with("plume://") || low.starts_with("chrome-extension://") || low == "about:blank"
        })
        .collect()
}

pub fn custom_accel(vk: u32, ctrl: bool, shift: bool, alt: bool) -> Option<Cmd> {
    KEYS.read().ok()?.iter().find(|k| k.0 == vk && k.1 == ctrl && k.2 == shift && k.3 == alt).map(|k| k.4)
}

fn ms_of(period: &str) -> u64 {
    match period {
        "12h" => 12 * 3_600_000,
        "1d" => 86_400_000,
        "3d" => 3 * 86_400_000,
        "30d" => 30 * 86_400_000,
        _ => 7 * 86_400_000,
    }
}

/// Dossier des données de Plume (profil).
pub fn data_file(name: &str) -> PathBuf {
    setup::data_dir().join(name)
}

/// The file `name` of the profile, `def` when there is none (what a damaged or held file means: store.rs).
pub fn load_json(name: &str, def: Value) -> Value {
    crate::store::json(&data_file(name)).good().unwrap_or(def)
}

pub fn save_json(name: &str, v: &Value) {
    crate::store::write(&data_file(name), v.to_string().as_bytes());
}

/// Keeps `max` sessions: the ones saved by themselves leave first, then the oldest. The newest (first) always stays.
fn trim_sessions(l: &mut Vec<Value>, max: usize) {
    while l.len() > max.max(1) {
        let i = l.iter().skip(1).rposition(|s| s["auto"] == true).map_or(l.len() - 1, |i| i + 1);
        l.remove(i);
    }
}

/// The groups of a saved session, with numbers free in `now` (a number may since belong to another group). → the tabs
/// with their new group (0: its group was not saved), and the groups to add.
fn renumber_groups(tabs: Vec<Value>, saved: &Value, now: &[Value]) -> (Vec<Value>, Vec<Value>) {
    let mut next = now.iter().filter_map(|g| g["id"].as_u64()).max().unwrap_or(0);
    let mut new: Vec<(u64, Value)> = vec![];
    for g in saved.as_array().into_iter().flatten() {
        let Some(old) = g["id"].as_u64().filter(|o| *o > 0 && !new.iter().any(|n| n.0 == *o)) else { continue };
        if tabs.iter().any(|t| t["g"].as_u64() == Some(old)) {
            next += 1;
            let mut g = g.clone();
            g["id"] = json!(next);
            new.push((old, g));
        }
    }
    let tabs = tabs
        .into_iter()
        .map(|mut t| {
            t["g"] = new.iter().find(|n| Some(n.0) == t["g"].as_u64()).map_or(json!(0), |n| n.1["id"].clone());
            t
        })
        .collect();
    (tabs, new.into_iter().map(|n| n.1).collect())
}

/// Boîte de dialogue « Enregistrer » / « Ouvrir » pour un fichier JSON (export / import).
pub fn pick_json(owner: HWND, save: bool, name: &str) -> Option<PathBuf> {
    let mut buf = [0u16; 1024];
    for (i, c) in name.encode_utf16().take(1000).enumerate() {
        buf[i] = c;
    }
    let filter: Vec<u16> = "JSON (*.json)\0*.json\0\0".encode_utf16().collect();
    let ext: Vec<u16> = "json\0".encode_utf16().collect();
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        lpstrDefExt: PCWSTR(ext.as_ptr()),
        Flags: if save { OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR } else { OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR },
        ..Default::default()
    };
    let ok = unsafe { if save { GetSaveFileNameW(&mut ofn) } else { GetOpenFileNameW(&mut ofn) } };
    ok.as_bool().then(|| {
        let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
        PathBuf::from(String::from_utf16_lossy(&buf[..n]))
    })
}

impl App {
    /* ---------- Raccourcis personnalisés ---------- */
    pub fn sync_keys(&self) {
        let c = &self.cfg;
        let mut k = vec![];
        for (on, key, cmd) in [("palette", "palKey", Cmd::Palette), ("tabSearch", "tsKey", Cmd::TabSearch), ("split", "splitKey", Cmd::Split)] {
            if c[on] == true
                && let Some((vk, a, b, d)) = parse_combo(c[key].as_str().unwrap_or(""))
            {
                k.push((vk, a, b, d, cmd));
            }
        }
        if c["zen"] != "off"
            && let Some((vk, a, b, d)) = parse_combo(c["zenKey"].as_str().unwrap_or(""))
        {
            k.push((vk, a, b, d, Cmd::Zen));
        }
        *KEYS.write().unwrap() = k;
    }

    /* ---------- #7 Espaces de travail ---------- */
    pub fn spaces_json(&self) -> Value {
        let mut l = self.spaces.clone();
        if !l.iter().any(|s| s["id"] == 0) {
            l.insert(0, json!({"id": 0, "name": "", "color": "blue", "icon": "home"}));
        }
        json!(l)
    }

    /// Change l'espace affiché dans la fenêtre courante : ses onglets remplacent ceux de l'espace quitté.
    pub fn switch_space(&mut self, sp: u32) {
        if sp == self.x.space || self.cfg["spaces"] != true {
            return;
        }
        self.unsplit();
        self.close_peek();
        let unload = self.cfg["spacesUnload"] == true;
        let mut cur = std::mem::take(&mut self.tabs);
        if let Some(t) = cur.get_mut(self.active) {
            t.left();
        }
        for t in cur.iter_mut() {
            if let Some(v) = &t.view {
                let _ = v.set_visible(false);
            }
            // (a page with something to lose stays: a form, a call, a sound, a download)
            if unload && self.may_unload(t) {
                t.view = None;
                t.still();
            }
        }
        let prev = self.x.space;
        self.x.stash.push((prev, cur, self.active));
        let (tabs, active) = match self.x.stash.iter().position(|s| s.0 == sp) {
            Some(i) => {
                let s = self.x.stash.remove(i);
                (s.1, s.2)
            }
            None => (vec![], 0),
        };
        self.x.space = sp;
        self.tabs = tabs;
        self.active = usize::MAX;
        if self.tabs.is_empty() {
            let p = self.private_win;
            self.new_tab(None, true, p);
        } else {
            self.activate(active.min(self.tabs.len() - 1));
        }
        self.save();
        self.push();
    }

    /// The space on screen has no tab left: another space of the window that has some takes its place (Main first).
    /// False: the window has no tab at all.
    pub fn show_stash(&mut self) -> bool {
        self.x.stash.retain(|s| !s.1.is_empty());
        let Some(i) = self.x.stash.iter().position(|s| s.0 == 0).or((!self.x.stash.is_empty()).then_some(0)) else { return false };
        let (sp, tabs, active) = self.x.stash.remove(i);
        self.x.space = sp;
        self.tabs = tabs;
        self.active = usize::MAX;
        self.activate(active.min(self.tabs.len() - 1));
        self.save();
        true
    }

    /// Spaces switched off: every tab of a window shows again in it.
    pub fn spaces_off(&mut self) {
        self.in_every_window(|app| {
            app.x.space = 0;
            app.tabs.extend(app.x.stash.drain(..).flat_map(|s| s.1));
            app.order_pins();
            app.push();
        });
    }

    pub fn space_nth(&mut self, n: usize) {
        if let Some(id) = self.spaces_json().as_array().and_then(|l| l.get(n)).and_then(|s| s["id"].as_u64()) {
            self.switch_space(id as u32);
        }
    }

    /* ---------- #8 Fermeture des onglets inactifs → archive ---------- */
    pub fn auto_close(&mut self) {
        let now = now_ms();
        let keep_days = self.cfg["archiveKeep"].as_u64().unwrap_or(30);
        if keep_days > 0 {
            let before = self.archive.len();
            self.archive.retain(|a| a["closed"].as_u64().unwrap_or(now) + keep_days * 86_400_000 > now);
            if self.archive.len() != before {
                save_json("archive.json", &json!(self.archive));
            }
        }
        if self.cfg["autoClose"] != true {
            return;
        }
        let limit = ms_of(self.cfg["autoCloseAfter"].as_str().unwrap_or("7d"));
        let skip = self.cfg["autoCloseSkip"] != false;
        let split = self.x.split.map(|s| [s.a, s.b]).unwrap_or_default();
        // jamais un onglet dont un téléchargement est en cours
        let old = |app: &App, t: &Tab| {
            !t.url.is_empty()
                && !t.private
                && t.lv + limit < now
                && !split.contains(&t.id)
                && !(skip && (t.pinned || t.group > 0 || app.protected(t)))
                && !app.dl_running(t.id)
        };
        let mut gone: Vec<Value> = vec![];
        let ids: Vec<u32> = self.tabs.iter().enumerate().filter(|(i, t)| *i != self.active && old(self, t)).map(|(_, t)| t.id).collect();
        for id in ids {
            if let Some(i) = self.idx(id) {
                gone.extend(self.tabs[i].to_reopen());
                self.close_tab(i);
            }
        }
        let mut stash = std::mem::take(&mut self.x.stash);
        for s in stash.iter_mut() {
            let (keep, out): (Vec<Tab>, Vec<Tab>) = std::mem::take(&mut s.1).into_iter().partition(|t| !old(self, t));
            gone.extend(out.iter().filter_map(Tab::to_reopen));
            s.2 = s.2.min(keep.len().saturating_sub(1));
            s.1 = keep;
        }
        stash.retain(|s| !s.1.is_empty());
        self.x.stash = stash;
        if !gone.is_empty() {
            for mut g in gone.into_iter().rev() {
                g["closed"] = json!(now);
                self.archive.insert(0, g);
            }
            self.archive.truncate(2000);
            save_json("archive.json", &json!(self.archive));
            self.push();
        }
    }

    /* ---------- #9 Écran partagé ---------- */
    pub fn split_rects(&self, r: Rect, sp: Split) -> (Rect, Rect) {
        let k = self.ui_scale() * self.scale();
        let gap = (8.0 * k) as i32;
        let (pos, size) = (r.position.to_physical::<i32>(1.0), r.size.to_physical::<u32>(1.0));
        let vert = self.cfg["splitDir"] != "h";
        let total = if vert { size.width as i32 } else { size.height as i32 };
        let first = ((total - gap) as f64 * sp.ratio.clamp(0.15, 0.85)) as i32;
        let second = (total - gap - first).max(0);
        let rect = |x: i32, y: i32, w: i32, h: i32| Rect {
            position: PhysicalPosition::new(x, y).into(),
            size: PhysicalSize::new(w.max(0) as u32, h.max(0) as u32).into(),
        };
        if vert {
            (rect(pos.x, pos.y, first, size.height as i32), rect(pos.x + first + gap, pos.y, second, size.height as i32))
        } else {
            (rect(pos.x, pos.y, size.width as i32, first), rect(pos.x, pos.y + first + gap, size.width as i32, second))
        }
    }

    pub fn split_with(&mut self, other: u32) {
        let Some(cur) = self.tabs.get(self.active).map(|t| t.id) else { return };
        if other == cur || self.cfg["split"] != true {
            return;
        }
        // une page plume:// (réglages en onglet…) n'a pas de page web à mettre côte à côte
        if internal(&self.tabs[self.active].url) || self.idx(other).is_some_and(|i| internal(&self.tabs[i].url)) {
            return;
        }
        let Some(i) = self.idx(other) else { return };
        if self.tabs[i].view.is_none() && !self.tabs[i].url.is_empty() {
            self.build_view(i);
        }
        let ratio = self.cfg["splitRatio"].as_f64().unwrap_or(50.0) / 100.0;
        self.x.split = Some(Split { a: cur, b: other, ratio });
        if let Some(v) = &self.tabs[i].view {
            let _ = v.set_memory_usage_level(MemoryUsageLevel::Normal);
            unsafe {
                if let Ok(c3) = v.webview().cast::<ICoreWebView2_3>() {
                    let _ = c3.Resume();
                }
            }
        }
        self.sync_scroll(true);
        self.relayout();
        self.push();
    }

    /// Raccourci : sépare l'écran avec l'onglet consulté juste avant (ou un nouvel onglet), ou le referme.
    pub fn split_toggle(&mut self) {
        if self.x.split.is_some() {
            return self.unsplit();
        }
        let cur = self.active;
        let best = self.tabs.iter().enumerate().filter(|(i, t)| *i != cur && !t.url.is_empty()).max_by_key(|(_, t)| t.lv).map(|(_, t)| t.id);
        match best {
            Some(id) => self.split_with(id),
            None => {
                let p = self.private_win;
                let keep = self.tabs[cur].id;
                self.new_tab(None, false, p);
                let nid = self.next_id;
                if let Some(a) = self.idx(keep) {
                    self.active = a;
                }
                self.split_with(nid);
            }
        }
    }

    /// The tab `id` leaves the window: a split screen with it ends.
    pub fn unsplit_from(&mut self, id: u32) {
        if self.x.split.is_some_and(|sp| sp.a == id || sp.b == id) {
            self.unsplit();
        }
    }

    pub fn unsplit(&mut self) {
        let Some(sp) = self.x.split.take() else { return };
        self.sync_scroll(false);
        let act = self.tabs.get(self.active).map(|t| t.id);
        let other = if act == Some(sp.a) { sp.b } else { sp.a };
        if let Some(i) = self.idx(other)
            && let Some(v) = &self.tabs[i].view
        {
            let _ = v.set_visible(false);
            self.tabs[i].left();
        }
        self.relayout();
        self.push();
    }

    /// Défilement synchronisé des deux pages (#9, désactivé par défaut).
    fn sync_scroll(&self, on: bool) {
        let Some(sp) = self.x.split else { return };
        let on = on && self.cfg["splitSync"] == true;
        for id in [sp.a, sp.b] {
            if let Some(i) = self.idx(id) {
                self.eval_tab(i, &format!("window.__plume&&__plume.sync({on})"));
            }
        }
    }

    /* ---------- #11 Coup d'œil ---------- */
    pub fn peek_rect(&self) -> Rect {
        let r = self.content_rect();
        let (pos, size) = (r.position.to_physical::<i32>(1.0), r.size.to_physical::<u32>(1.0));
        let pct = self.cfg["peekSize"].as_f64().unwrap_or(80.0).clamp(40.0, 100.0) / 100.0;
        let k = self.ui_scale() * self.scale();
        let bar = (48.0 * k) as i32;
        let w = (size.width as f64 * pct) as i32;
        let h = ((size.height as f64 - bar as f64) * pct) as i32;
        let x = pos.x + (size.width as i32 - w) / 2;
        let y = pos.y + bar + ((size.height as i32 - bar) - h) / 2;
        Rect { position: PhysicalPosition::new(x, y).into(), size: PhysicalSize::new(w.max(100) as u32, h.max(100) as u32).into() }
    }

    pub fn open_peek(&mut self, url: &str) {
        self.close_peek();
        let (wid, p1, p2) = (self.wid, self.proxy.clone(), self.proxy.clone());
        // même profil que l'onglet qui l'ouvre : InPrivate dans une fenêtre InPrivate (jamais les cookies, le cache
        // ni l'historique du profil normal), son conteneur sinon
        let (private, cont) = self.tabs.get(self.active).map_or((false, 0), |t| (t.private, t.cont));
        let private = private || self.private_win;
        let mut b = WebViewBuilder::new().with_environment(self.env.clone()).with_incognito(private);
        if cont > 0 && !private {
            b = b.with_profile_name(format!("plume-c{cont}"));
        }
        // l'adresse n'est chargée qu'une fois les protections en place (plus bas) : la première page passe par elles
        let built = b
            .with_bounds(self.peek_rect())
            .with_devtools(true)
            .with_initialization_script_for_main_only(
                "addEventListener('keydown',e=>{if(e.key==='Escape'){try{window.ipc.postMessage('{\"c\":\"peek-close\"}')}catch(x){}}},true)",
                true,
            )
            // lien ou fenêtre au clic → onglet de Plume (http et https seulement) ; script sans clic → bloqué
            .with_new_window_req_handler(move |u, f| {
                if f.user_initiated {
                    let _ = p1.send_event(Ev::Open(wid, u, crate::guard::Src::Page));
                }
                NewWindowResponse::Deny
            })
            .with_ipc_handler(move |r| {
                if r.body().contains("peek-close") {
                    let _ = p2.send_event(Ev::Ui(wid, r#"{"c":"peek-close"}"#.into()));
                }
            })
            .build_as_child(&self.window);
        if let Ok(v) = built {
            clip_siblings(&v);
            let p3 = self.proxy.clone();
            // les protections d'un onglet (bloqueur, mode focus, téléchargements de Plume), sous un identifiant à part
            // comme une fenêtre popup ; les raccourcis restent ceux de la fenêtre
            let pid = self.next();
            unsafe {
                let _ = hook_tab(&v, pid, wid, private, &self.proxy);
                let _ = hook_accel(&v.controller(), &self.proxy, Who::Win(wid));
                // la barre du coup d'œil suit le document affiché (redirections, liens suivis dans l'aperçu)
                let mut tok = 0i64;
                let _ = v.webview().add_SourceChanged(
                    &webview2_com::SourceChangedEventHandler::create(Box::new(move |s, _| {
                        if let Some(s) = s {
                            let mut u = windows::core::PWSTR::null();
                            s.Source(&mut u)?;
                            let u = webview2_com::take_pwstr(u);
                            let _ = p3.send_event(Ev::Do(Box::new(move |app: &mut App| {
                                if !private {
                                    app.note_visit(cont, &u);
                                }
                                if app.focus_win(wid) && app.x.peek.is_some() && app.x.peek_url != u && u != "about:blank" {
                                    app.x.peek_url = u.clone();
                                    app.js(&format!("peekUrl({})", json!(u)));
                                }
                            })));
                        }
                        Ok(())
                    })),
                    &mut tok,
                );
            }
            let _ = v.load_url(url);
            let _ = v.focus();
            self.x.peek = Some(v);
            self.x.peek_url = url.to_string();
            self.x.peek_id = pid;
            self.js(&format!("peekOpen({})", json!(url)));
        }
    }

    pub fn close_peek(&mut self) {
        if self.x.peek.take().is_some() {
            self.x.peek_url.clear();
            self.js("peekClosed()");
            self.refocus();
        }
    }

    /* ---------- #10 Recherche dans les onglets ---------- */
    fn all_tabs(&self) -> Value {
        let c = &self.cfg;
        // favicon d'un onglet InPrivate : jamais chargé par l'interface (elle est dans le profil normal)
        let tab = |t: &Tab, w: u32, sp: u32, here: bool| json!({"id": t.id, "t": t.title, "u": t.shown(), "f": if t.private { "" } else { t.fav.as_str() }, "w": w, "sp": sp, "here": here, "c": t.cont});
        let mut l: Vec<Value> = self.tabs.iter().filter(|t| !t.url.is_empty()).map(|t| tab(t, self.wid, self.x.space, true)).collect();
        for (sp, tabs, _) in &self.x.stash {
            l.extend(tabs.iter().filter(|t| !t.url.is_empty()).map(|t| tab(t, self.wid, *sp, false)));
        }
        if c["tsWindows"] != false {
            for w in &self.others {
                l.extend(w.tabs.iter().filter(|t| !t.url.is_empty()).map(|t| tab(t, w.wid, w.x.space, false)));
                for (sp, tabs, _) in &w.x.stash {
                    l.extend(tabs.iter().filter(|t| !t.url.is_empty()).map(|t| tab(t, w.wid, *sp, false)));
                }
            }
        }
        let closed = if c["tsClosed"] != false { json!(self.closed.iter().rev().cloned().collect::<Vec<_>>()) } else { json!([]) };
        let archive = if c["tsArchive"] != false { json!(self.archive) } else { json!([]) };
        json!({"tabs": l, "closed": closed, "archive": archive})
    }

    /// Va à un onglet : autre fenêtre, autre espace ou onglet de la fenêtre.
    fn goto_tab(&mut self, id: u32) {
        if !self.focus_tab(id) {
            // onglet rangé dans un espace d'une fenêtre ?
            if let Some(w) = self.others.iter().position(|w| w.x.stash.iter().any(|s| s.1.iter().any(|t| t.id == id))) {
                self.bring(w);
            }
        }
        if let Some(sp) = self.x.stash.iter().find(|s| s.1.iter().any(|t| t.id == id)).map(|s| s.0) {
            self.switch_space(sp);
        }
        if let Some(i) = self.idx(id) {
            self.activate(i);
        }
        self.window.set_focus();
    }

    /* ---------- #12 Sessions ---------- */
    fn session_tabs<'a>(&self, tabs: impl IntoIterator<Item = &'a Tab>) -> Vec<Value> {
        let notes = self.cfg["notesInSess"] == true;
        tabs.into_iter()
            .filter(|t| !t.url.is_empty() && !t.private)
            .map(|t| {
                let mut v = json!({"u": t.url, "t": t.title, "f": t.fav, "g": t.group, "pin": t.pinned, "c": t.cont});
                if notes && let Some(n) = self.note_of(&t.url) {
                    v["note"] = json!(n);
                }
                v
            })
            .collect()
    }

    /// The tabs of a session being opened again, their groups back with them.
    fn session_groups(&mut self, tabs: Vec<Value>, saved: &Value) -> Vec<Value> {
        let (tabs, groups) = renumber_groups(tabs, saved, &self.groups);
        self.groups.extend(groups);
        tabs
    }

    pub fn save_session(&mut self, name: &str, tabs: Vec<Value>, auto: bool) {
        if tabs.is_empty() {
            return;
        }
        let id = self.sessions.iter().filter_map(|s| s["id"].as_u64()).max().unwrap_or(0) + 1;
        if auto {
            self.sessions.retain(|s| s["auto"] != true);
        }
        let used: Vec<&Value> =
            self.groups.iter().filter(|g| tabs.iter().any(|t| t["g"].as_u64().is_some_and(|x| x > 0 && Some(x) == g["id"].as_u64()))).collect();
        let kept = json!({"id": id, "n": name, "t": now_ms(), "auto": auto, "groups": used, "tabs": tabs});
        self.sessions.insert(0, kept);
        let max = self.cfg["sessMax"].as_u64().unwrap_or(20) as usize;
        trim_sessions(&mut self.sessions, max);
        save_json("sessions.json", &json!(self.sessions));
    }

    /// The tabs of the last normal window, closed before the InPrivate ones (`App::kept`), as `session_tabs` gives them.
    fn kept_tabs(&self) -> Vec<Value> {
        let notes = self.cfg["notesInSess"] == true;
        let mut tabs: Vec<Value> = self.kept.iter().filter_map(|w| w["session"].as_array()).flatten().cloned().collect();
        for t in tabs.iter_mut() {
            if let Some(m) = t.as_object_mut() {
                m.retain(|k, _| k != "sp" && k != "lv");
            }
            if let Some(n) = self.note_of(&str_of(&t["u"])).filter(|_| notes) {
                t["note"] = json!(n);
            }
        }
        tabs
    }

    /// Plume se ferme : dernière session gardée automatiquement (#12).
    pub fn on_quit(&mut self) {
        self.close_peek();
        if self.cfg["sessions"] == true && self.cfg["sessAuto"] == true {
            let mut tabs = self.kept_tabs();
            tabs.extend(self.session_tabs(&self.tabs));
            for (_, t, _) in &self.x.stash {
                tabs.extend(self.session_tabs(t));
            }
            for w in &self.others {
                tabs.extend(self.session_tabs(&w.tabs));
                for (_, t, _) in &w.x.stash {
                    tabs.extend(self.session_tabs(t));
                }
            }
            let name = crate::i18n::tr("Last session");
            self.save_session(name, tabs, true);
        }
        self.clear_on_exit(); // #20
    }

    /* ---------- #13 Notes d'onglet (chiffrées avec le coffre s'il existe) ---------- */
    pub fn note_key(&self, url: &str) -> String {
        if self.cfg["notesScope"] == "tab" { format!("url:{}", url.split('#').next().unwrap_or(url)) } else { format!("site:{}", import::host_of(url)) }
    }

    pub fn note_of(&self, url: &str) -> Option<String> {
        self.notes.as_ref()?.get(self.note_key(url))?.as_str().map(String::from)
    }

    /// Charge les notes : en clair sans coffre, sinon déchiffrées seulement quand le coffre est ouvert.
    pub fn load_notes(&mut self) {
        let plain = data_file("notes.json");
        let sealed = data_file("notes.bin");
        if self.vault.exists() && !self.vault.unlocked() {
            self.notes = None;
            return;
        }
        let map = |v: Option<Value>| v.filter(Value::is_object).unwrap_or(json!({}));
        if !self.vault.exists() {
            self.notes = Some(map(crate::store::json(&plain).good()));
            return;
        }
        let kept = match crate::store::bytes(&sealed) {
            crate::store::Found::Good(b) => {
                let v = self.vault.open(&b).and_then(|p| serde_json::from_slice::<Value>(&p).ok());
                if v.is_none() && !crate::store::set_aside(&sealed) {
                    self.notes = None; // sealed for another vault and still in place: left alone
                    return;
                }
                v
            }
            crate::store::Found::Held => {
                self.notes = None;
                return;
            }
            _ => None,
        };
        // notes written while there was no vault (before it, or since the last one was deleted): sealed now
        let mut all = map(kept.clone());
        let clear = crate::store::json(&plain).good();
        for (k, v) in map(clear.clone()).as_object().into_iter().flatten() {
            all[k] = v.clone();
        }
        self.notes = Some(all);
        if clear.is_some() && self.save_notes() {
            let _ = std::fs::remove_file(&plain);
        }
    }

    pub fn save_notes(&self) -> bool {
        let Some(n) = &self.notes else { return false };
        if !self.vault.exists() {
            return crate::store::write(&data_file("notes.json"), n.to_string().as_bytes());
        }
        self.vault.seal(n.to_string().as_bytes()).is_some_and(|b| crate::store::write(&data_file("notes.bin"), &b))
    }

    /// The vault is deleted: the notes sealed with its key go with it (nothing can open them any more).
    pub fn notes_reset(&mut self) {
        let _ = std::fs::remove_file(data_file("notes.bin"));
        self.load_notes();
    }

    pub fn has_note(&self, url: &str) -> bool {
        self.cfg["notes"] == true && self.cfg["notesIcon"] == true && !url.is_empty() && self.note_of(url).is_some()
    }

    /* ---------- Messages de l'interface (0.7, onglets) ---------- */
    pub fn on_ui07(&mut self, c: &str, v: &Value) {
        let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
        let id = v["id"].as_u64().unwrap_or(0) as u32;
        match c {
            // espaces
            "space" => self.switch_space(v["sp"].as_u64().unwrap_or(0) as u32),
            "space-new" => {
                let id = self.spaces.iter().filter_map(|s| s["id"].as_u64()).max().unwrap_or(0) + 1;
                self.spaces.push(json!({"id": id, "name": s("name").chars().take(30).collect::<String>(), "color": s("color"), "icon": s("icon")}));
                self.switch_space(id as u32);
                self.save();
                self.push();
            }
            "space-set" => {
                let sid = v["sp"].as_u64();
                if !self.spaces.iter().any(|x| x["id"].as_u64() == sid) && sid == Some(0) {
                    self.spaces.insert(0, json!({"id": 0, "name": "", "color": "blue", "icon": "home"}));
                }
                if let Some(x) = self.spaces.iter_mut().find(|x| x["id"].as_u64() == sid) {
                    for k in ["name", "color", "icon", "cont"] {
                        if !v[k].is_null() {
                            x[k] = v[k].clone();
                        }
                    }
                }
                self.save();
                self.push();
            }
            "space-del" => {
                let sid = v["sp"].as_u64().unwrap_or(0) as u32;
                if sid == 0 {
                    return;
                }
                // ses onglets rejoignent l'espace Principal, dans chaque fenêtre
                let me = self.wid;
                for w in self.others.iter().map(|w| w.wid).chain([me]).collect::<Vec<_>>() {
                    self.focus_win(w);
                    if self.x.space == sid {
                        // (a window with nothing in Main keeps showing these tabs, now in Main)
                        self.x.space = 0;
                        if let Some(i) = self.x.stash.iter().position(|s| s.0 == 0) {
                            self.tabs.extend(self.x.stash.remove(i).1);
                        }
                    } else if let Some(i) = self.x.stash.iter().position(|s| s.0 == sid) {
                        let (_, tabs, _) = self.x.stash.remove(i);
                        if self.x.space == 0 {
                            self.tabs.extend(tabs);
                        } else if let Some(m) = self.x.stash.iter_mut().find(|s| s.0 == 0) {
                            m.1.extend(tabs);
                        } else {
                            self.x.stash.push((0, tabs, 0));
                        }
                    }
                    self.order_pins();
                    self.push();
                }
                // favourites kept for that space only would show nowhere
                marks::to_main(&mut self.bookmarks, sid);
                self.spaces.retain(|x| x["id"].as_u64() != Some(sid as u64));
                self.save();
                self.push();
            }
            "tab-space" => {
                // envoyer un onglet dans un autre espace
                let sp = v["sp"].as_u64().unwrap_or(0) as u32;
                if sp != self.x.space
                    && let Some(i) = self.idx(id).filter(|_| self.tabs.len() > 1)
                {
                    self.unsplit_from(id);
                    let mut t = self.tabs.remove(i);
                    if let Some(w) = &t.view {
                        let _ = w.set_visible(false);
                    }
                    if i == self.active {
                        t.left();
                    }
                    if self.cfg["spacesUnload"] == true && self.may_unload(&t) {
                        t.view = None;
                        t.still();
                    }
                    match self.x.stash.iter_mut().find(|s| s.0 == sp) {
                        Some(s) => s.1.push(t),
                        None => self.x.stash.push((sp, vec![t], 0)),
                    }
                    let a = if i < self.active { self.active - 1 } else { self.active.min(self.tabs.len() - 1) };
                    self.active = usize::MAX;
                    self.activate(a);
                    self.save();
                }
            }
            // archive
            "archive-get" => self.js(&format!("ARCH({})", json!(self.archive))),
            "archive-open" | "archive-del" => {
                let i = v["i"].as_u64().unwrap_or(u64::MAX) as usize;
                if i < self.archive.len() {
                    let a = self.archive.remove(i);
                    save_json("archive.json", &json!(self.archive));
                    if c == "archive-open" {
                        self.open_kept(&a);
                    }
                }
                self.js(&format!("ARCH({})", json!(self.archive)));
            }
            "archive-clear" => {
                self.archive.clear();
                save_json("archive.json", &json!(self.archive));
                self.js("ARCH([])");
            }
            // écran partagé
            "split-with" => self.split_with(id),
            "split-close" => self.unsplit(),
            "split-toggle" => self.split_toggle(),
            "split-ratio" => {
                if let Some(sp) = self.x.split.as_mut() {
                    sp.ratio = v["r"].as_f64().unwrap_or(0.5).clamp(0.15, 0.85);
                    self.relayout();
                }
            }
            "split-swap" => {
                if let Some(sp) = self.x.split.as_mut() {
                    std::mem::swap(&mut sp.a, &mut sp.b);
                    self.relayout();
                    self.push();
                }
            }
            // recherche dans les onglets
            "all-tabs" => self.js(&format!("ALLTABS({})", self.all_tabs())),
            "goto-tab" => self.goto_tab(id),
            "reopen-url" => {
                let one = |x: &Value| x["u"] == v["u"] && (v["cn"].is_null() || x["c"] == v["cn"]);
                let x = self.closed.iter().rposition(one).map(|p| self.closed.remove(p));
                self.open_kept(&x.unwrap_or_else(|| json!({"u": s("u"), "c": v["cn"]})));
            }
            // coup d'œil
            "peek-close" => self.close_peek(),
            "peek-tab" => {
                let u = self.x.peek_url.clone();
                self.close_peek();
                if !u.is_empty() {
                    // le profil du coup d'œil : InPrivate (new_tab dans une fenêtre InPrivate) ou le conteneur de l'onglet
                    let cont = self.tabs.get(self.active).map_or(0, |t| t.cont);
                    self.open_cont = (cont > 0).then_some(cont);
                    self.new_tab(Some(u), true, false);
                }
            }
            // sessions
            "sess-list" => self.js(&format!("SESS({})", json!(self.sessions))),
            "sess-save" => {
                let g = v["g"].as_u64().unwrap_or(0) as u32;
                let list = self.session_tabs(self.tabs.iter().filter(|t| g == 0 || t.group == g));
                if list.is_empty() {
                    return; // (nothing but empty or InPrivate tabs: the interface does not offer it)
                }
                let name = s("name");
                self.save_session(if name.trim().is_empty() { "Session" } else { name.trim() }, list, false);
                self.js(&format!("SESS({})", json!(self.sessions)));
                self.toast("sess-saved");
            }
            "sess-open" => {
                let sid = v["sid"].as_u64();
                if let Some(sess) = self.sessions.iter().find(|x| x["id"].as_u64() == sid).cloned() {
                    // (une session importée avant ce contrôle est déjà enregistrée : vérifiée ici aussi)
                    let tabs = session_tabs_ok(sess["tabs"].as_array().cloned().unwrap_or_default());
                    if tabs.is_empty() {
                        return;
                    }
                    // les notes enregistrées avec la session reviennent aussi
                    if let Some(n) = self.notes.as_mut() {
                        for t in &tabs {
                            if let Some(txt) = t["note"].as_str() {
                                let k = if self.cfg["notesScope"] == "tab" {
                                    format!("url:{}", str_of(&t["u"]).split('#').next().unwrap_or(""))
                                } else {
                                    format!("site:{}", import::host_of(&str_of(&t["u"])))
                                };
                                n[&k] = json!(txt);
                            }
                        }
                        self.save_notes();
                    }
                    let tabs = self.session_groups(tabs, &sess["groups"]);
                    self.want_window.push(WinReq { url: None, private: false, tab: None, restore: tabs, active: 0, pos: None, space: self.x.space });
                }
            }
            "sess-rename" => {
                let sid = v["sid"].as_u64();
                if let Some(x) = self.sessions.iter_mut().find(|x| x["id"].as_u64() == sid) {
                    x["n"] = json!(s("name").chars().take(60).collect::<String>());
                    x["auto"] = json!(false);
                }
                save_json("sessions.json", &json!(self.sessions));
                self.js(&format!("SESS({})", json!(self.sessions)));
            }
            "sess-del" => {
                let sid = v["sid"].as_u64();
                self.sessions.retain(|x| x["id"].as_u64() != sid);
                save_json("sessions.json", &json!(self.sessions));
                self.js(&format!("SESS({})", json!(self.sessions)));
            }
            "sess-export" => {
                let owner = HWND(self.window.hwnd() as _);
                if let Some(p) = pick_json(owner, true, "plume-sessions.json") {
                    let text = serde_json::to_string_pretty(&json!({"plume": "sessions", "v": 1, "sessions": self.sessions})).unwrap_or_default();
                    self.toast(if std::fs::write(p, text).is_ok() { "sess-exported" } else { "file-fail" });
                }
            }
            "sess-import" => {
                let owner = HWND(self.window.hwnd() as _);
                if let Some(p) = pick_json(owner, false, "") {
                    let v: Value = std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
                    let list = v["sessions"].as_array().or(v.as_array()).cloned().unwrap_or_default();
                    let mut next = self.sessions.iter().filter_map(|s| s["id"].as_u64()).max().unwrap_or(0);
                    let mut n = 0;
                    for mut x in list.into_iter().filter(|x| x["tabs"].is_array()) {
                        let mut tabs = session_tabs_ok(x["tabs"].as_array().cloned().unwrap_or_default());
                        // (the containers of another PC have their own numbers)
                        tabs.iter_mut().filter_map(Value::as_object_mut).for_each(|t| drop(t.remove("c")));
                        x["tabs"] = json!(tabs);
                        if x["tabs"].as_array().is_none_or(|t| t.is_empty()) {
                            continue;
                        }
                        next += 1;
                        n += 1;
                        x["id"] = json!(next);
                        x["auto"] = json!(false);
                        self.sessions.push(x);
                    }
                    save_json("sessions.json", &json!(self.sessions));
                    self.js(&format!("SESS({})", json!(self.sessions)));
                    self.js(&format!("toast('sess-imported',{})", json!({"n": n})));
                }
            }
            // notes
            "note-get" => {
                let u = self.idx(id).map(|i| self.tabs[i].url.clone()).unwrap_or_else(|| s("u"));
                let locked = self.notes.is_none();
                let txt = self.note_of(&u).unwrap_or_default();
                self.js(&format!("NOTE({})", json!({"id": id, "u": u, "key": self.note_key(&u), "text": txt, "locked": locked})));
            }
            "note-set" => {
                // the page the note was opened for: the tab may show another one since
                let u = Some(s("u")).filter(|u| !u.is_empty()).or_else(|| self.idx(id).map(|i| self.tabs[i].url.clone())).unwrap_or_default();
                let key = self.note_key(&u);
                if let Some(n) = self.notes.as_mut() {
                    let t = s("text");
                    if t.trim().is_empty() {
                        if let Some(m) = n.as_object_mut() {
                            m.remove(&key);
                        }
                    } else {
                        n[&key] = json!(t.chars().take(20000).collect::<String>());
                    }
                    self.save_notes();
                }
                self.push();
            }
            _ => self.on_ui07b(c, v),
        }
    }

    /* ---------- Messages des pages (0.7) ---------- */
    pub fn on_page07(&mut self, i: usize, c: &str, v: &Value, trusted: bool) {
        match c {
            // Maj+clic (ou autre déclencheur choisi) sur un lien : seulement juste après le clic de la personne
            "peek" if trusted => {
                if self.cfg["peek"] == true {
                    let u = str_of(&v["u"]);
                    if u.starts_with("http") {
                        self.open_peek(&u);
                    }
                }
            }
            "scroll" => {
                // défilement synchronisé de l'écran partagé
                if let Some(sp) = self.x.split {
                    let me = self.tabs[i].id;
                    let other = if me == sp.a {
                        sp.b
                    } else if me == sp.b {
                        sp.a
                    } else {
                        return;
                    };
                    if let Some(j) = self.idx(other) {
                        self.eval_tab(j, &format!("window.__plume&&__plume.scrollTo({})", v["f"].as_f64().unwrap_or(0.0)));
                    }
                }
            }
            _ => self.on_page07b(i, c, v, trusted),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortcut_is_read_as_the_keys_it_names() {
        assert_eq!(parse_combo("Ctrl+K"), Some((0x4B, true, false, false)));
        assert_eq!(parse_combo("Ctrl+Shift+Z"), Some((0x5A, true, true, false)));
        assert_eq!(parse_combo("Alt+1"), Some((0x31, false, false, true)));
        assert_eq!(parse_combo("Shift+F9"), Some((0x78, false, true, false)));
        assert_eq!(parse_combo("Alt+ArrowUp"), Some((0x26, false, false, true)));
        // the code of a character is not the number of its key
        for bad in ["Alt+&", "Ctrl+,", "Ctrl+.", "Ctrl+Shift+!", "Ctrl++", "Alt+É", "Ctrl+", "Alt+PageDown", ""] {
            assert_eq!(parse_combo(bad), None, "{bad}");
        }
    }

    #[test]
    fn sessions_kept_by_hand_outlive_the_automatic_ones() {
        let mut l: Vec<Value> = [("new", false), ("a", false), ("auto", true), ("b", false), ("c", false)].map(|(n, a)| json!({"n": n, "auto": a})).to_vec();
        let names = |l: &[Value]| l.iter().map(|s| str_of(&s["n"])).collect::<Vec<_>>();
        trim_sessions(&mut l, 4);
        assert_eq!(names(&l), ["new", "a", "b", "c"]);
        trim_sessions(&mut l, 2);
        assert_eq!(names(&l), ["new", "a"], "then the oldest");
        // closing Plume at the limit: the automatic one just made is kept, the oldest leaves
        let mut l = vec![json!({"n": "last", "auto": true}), json!({"n": "a"}), json!({"n": "b"})];
        trim_sessions(&mut l, 2);
        assert_eq!(names(&l), ["last", "a"]);
    }

    /// A session opened again used to give its tabs to whichever group now had the same number.
    #[test]
    fn a_session_brings_its_own_groups_back() {
        let tabs = vec![json!({"u": "a", "g": 1}), json!({"u": "b", "g": 2}), json!({"u": "c", "g": 0}), json!({"u": "d", "g": 9})];
        let saved = json!([{"id": 1, "name": "Work", "color": "red"}, {"id": 2, "name": "Home"}, {"id": 5, "name": "unused"}]);
        let (tabs, groups) = renumber_groups(tabs, &saved, &[json!({"id": 1, "name": "Other"}), json!({"id": 3})]);
        assert_eq!(tabs.iter().map(|t| t["g"].as_u64().unwrap()).collect::<Vec<_>>(), [4, 5, 0, 0]);
        assert_eq!(groups, [json!({"id": 4, "name": "Work", "color": "red"}), json!({"id": 5, "name": "Home"})]);
    }

    /// A session file (imported, or imported before this check and already stored) opens only what a session saved by
    /// Plume can hold; a person's own local files still open.
    #[test]
    fn sessions_hold_only_what_plume_saves() {
        let t = |u: &str| json!({"u": u, "t": "x"});
        let list = vec![
            t("https://example.com/"),
            t("http://127.0.0.1:8000/x"),
            t("file:///C:/Users/x/page.html"),
            t("plume://settings"),
            t("chrome-extension://abcdefghijklmnopabcdefghijklmnop/options.html"),
            t("about:blank"),
            t("file://attacker.example/share/x.html"),
            t("file:////attacker.example/share/x.html"),
            t("\\\\attacker.example\\share\\x.html"),
            t("javascript:alert(1)"),
            t("data:text/html,x"),
            t("ms-settings:privacy"),
            json!({"t": "no address"}),
        ];
        let kept: Vec<String> = session_tabs_ok(list).iter().map(|x| str_of(&x["u"])).collect();
        assert_eq!(
            kept,
            [
                "https://example.com/",
                "http://127.0.0.1:8000/x",
                "file:///C:/Users/x/page.html",
                "plume://settings",
                "chrome-extension://abcdefghijklmnopabcdefghijklmnop/options.html",
                "about:blank"
            ]
        );
    }
}
