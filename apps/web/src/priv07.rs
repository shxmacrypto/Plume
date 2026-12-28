// Plume 0.7 · Confidentialité (#19–#25) : conteneurs, effacement à la fermeture, rapport de confidentialité,
// générateur et audit des mots de passe, fuites (HIBP), Windows Hello et DNS sécurisé.
use super::*;
use std::sync::mpsc;
use webview2_com::{CallDevToolsProtocolMethodCompletedHandler, ClearBrowsingDataCompletedHandler, GetCookiesCompletedHandler};

/// Site gardé (liste « Sites gardés ») : le site lui-même ou un de ses sous-domaines.
pub fn kept(list: &[String], host: &str) -> bool {
    let h = host.trim_start_matches('.').trim_start_matches("www.");
    let h = h.split(':').next().unwrap_or(h); // sans le port
    list.iter().any(|k| {
        let k = k.trim().trim_start_matches("www.");
        !k.is_empty() && (h == k || h.ends_with(&format!(".{k}")))
    })
}

/// DNS sécurisé (#25) : (mode du navigateur, adresse du serveur) ; None si désactivé ou adresse personnalisée invalide.
pub fn doh_config(c: &Value) -> Option<(&'static str, String)> {
    if c["doh"] != true {
        return None;
    }
    let t = match c["dohProv"].as_str().unwrap_or("cloudflare") {
        "quad9" => "https://dns.quad9.net/dns-query",
        "nextdns" => "https://dns.nextdns.io",
        "google" => "https://dns.google/dns-query",
        "custom" => c["dohUrl"].as_str().map(str::trim).filter(|u| u.starts_with("https://") && u.len() > 12 && !u.contains(char::is_whitespace))?,
        _ => "https://cloudflare-dns.com/dns-query",
    };
    // « secure » : toujours ce fournisseur (vérifié : 1.1.1.1/help → DoH oui). « automatic » : le moteur
    // chiffre le DNS du réseau si son fournisseur le permet et ignore le fournisseur choisi (comme Chrome).
    Some((if c["dohMode"] == "auto" { "automatic" } else { "secure" }, t.to_string()))
}

/// WebView2 ignore les drapeaux de DoH : on écrit le réglage du navigateur lui-même (« Local State »,
/// lu au démarrage du moteur), seulement s'il change. Désactivé → réglage retiré (défaut du moteur).
pub fn doh_prefs(dir: &std::path::Path, c: &Value) {
    let p = dir.join("EBWebView").join("Local State");
    // the engine keeps the key of its cookies and saved passwords in this file: written only when it was read whole
    let mut st = match store::bytes(&p) {
        store::Found::Good(b) => match store::parse(&b).filter(Value::is_object) {
            Some(v) => v,
            None => return,
        },
        store::Found::Absent => json!({}),
        _ => return,
    };
    let want = doh_config(c).map(|(m, t)| json!({"mode": m, "templates": t}));
    let cur = st.get("dns_over_https").cloned();
    match want {
        Some(w) if cur.as_ref() != Some(&w) => st["dns_over_https"] = w,
        None if cur.is_some() => {
            st.as_object_mut().unwrap().remove("dns_over_https");
        }
        _ => return,
    }
    let _ = std::fs::create_dir_all(p.parent().unwrap());
    store::write(&p, st.to_string().as_bytes());
}

/// Pompe les messages de la fenêtre en attendant `n` réponses de WebView2 (au plus jusqu'à `deadline`).
/// Renvoie true si toutes sont arrivées.
fn pump_until(rx: &mpsc::Receiver<()>, n: usize, deadline: Instant) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage};
    let mut got = 0;
    let mut msg = MSG::default();
    while got < n && Instant::now() < deadline {
        while rx.try_recv().is_ok() {
            got += 1;
        }
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    while rx.try_recv().is_ok() {
        got += 1;
    }
    got >= n
}

/// Effacement à la fermeture qui n'a pas pu finir : refait au démarrage suivant, avant toute page.
const PENDING: &str = "clear-pending.json";

/// Les conteneurs dont le profil existe sur le disque : leurs cookies sont effacés même sans onglet ouvert
/// (cookies des sessions précédentes compris). `exists(id)` dit si le dossier du profil `plume-c<id>` existe.
pub fn clear_conts(cfg: &Value, exists: impl Fn(u32) -> bool) -> Vec<u32> {
    cfg["contList"].as_array().into_iter().flatten().filter_map(|c| c["id"].as_u64()).map(|i| i as u32).filter(|i| *i > 0 && exists(*i)).collect()
}

/// Le dossier WebView2 du profil d'un conteneur.
pub fn cont_profile_exists(id: u32) -> bool {
    setup::data_dir().join("EBWebView").join(format!("WV2Profile_plume-c{id}")).is_dir()
}

/// The number of a new container: one that no container ever had. It names the profile, so the cookies and sign-ins.
/// `top`: the highest given so far; `exists`: a profile has this number on the disk.
pub fn cont_number(list: &[Value], top: u64, exists: impl Fn(u64) -> bool) -> u64 {
    let mut n = list.iter().filter_map(|c| c["id"].as_u64()).fold(top, u64::max) + 1;
    while exists(n) {
        n += 1;
    }
    n
}

/// The sites visited since the last clearing, while Plume clears them when it closes: a bad end does not forget them.
const VISITED: &str = "clear-sites.json";

/// The host of a web address as its storage is kept: port and "www." included, never the user's name.
fn visited_host(url: &str) -> Option<String> {
    site07::origin(url).and_then(|o| o.split_once("://").map(|(_, h)| h.to_string()))
}

/// The hosts that one site (written without "www.") may have used: itself, and the same with "www.".
fn both_hosts(site: &str) -> Vec<String> {
    let name = site.split(':').next().unwrap_or("");
    let www = name.contains('.') && name.parse::<std::net::Ipv4Addr>().is_err();
    std::iter::once(site.to_string()).chain(www.then(|| format!("www.{site}"))).collect()
}

/// `[[container, host], …]`, as the list of visited sites and the plan of a clearing write it.
fn sites_of(v: &Value) -> Vec<(u32, String)> {
    v.as_array().into_iter().flatten().filter_map(|x| Some((x[0].as_u64()? as u32, x[1].as_str().filter(|h| !h.is_empty())?.to_string()))).collect()
}

/// The sites of a plan left by an earlier run. Plume Web 2.3 wrote them without "www." (and without `"hosts"`).
fn plan_sites(plan: &Value) -> Vec<(u32, String)> {
    let l = sites_of(&plan["sites"]);
    if plan["hosts"] == true { l } else { l.into_iter().flat_map(|(c, h)| both_hosts(&h).into_iter().map(move |h| (c, h))).collect() }
}

/// The addresses of a saved session (`plume.json`), with their container.
fn session_sites(saved: &Value) -> Vec<(u32, String)> {
    let windows = saved["windows"].as_array().into_iter().flatten().map(|w| &w["session"]);
    let tabs = std::iter::once(&saved["session"]).chain(windows).filter_map(Value::as_array).flatten();
    tabs.filter_map(|t| Some((t["c"].as_u64().unwrap_or(0) as u32, visited_host(t["u"].as_str()?)?))).collect()
}

const STORAGE: &str = "local_storage,indexeddb,websql,service_workers,cache_storage,file_systems,shader_cache";

/// Supprime les cookies (tous, ou ceux envoyés à `uri`) sauf ceux des sites gardés. Rend true si l'appel est parti.
unsafe fn drop_cookies(w: &ICoreWebView2, uri: &str, keep: Vec<String>, tx: Option<mpsc::Sender<()>>) -> bool {
    unsafe {
        let Ok(cm) = w.cast::<ICoreWebView2_2>().and_then(|w2| w2.CookieManager()) else { return false };
        let cm2 = cm.clone();
        cm.GetCookies(
            &HSTRING::from(uri),
            &GetCookiesCompletedHandler::create(Box::new(move |_, list| {
                if let Some(l) = list {
                    let mut n = 0u32;
                    l.Count(&mut n)?;
                    for j in 0..n {
                        let ck = l.GetValueAtIndex(j)?;
                        let mut d = PWSTR::null();
                        ck.Domain(&mut d)?;
                        if !kept(&keep, &webview2_com::take_pwstr(d)) {
                            let _ = cm2.DeleteCookie(&ck);
                        }
                    }
                }
                if let Some(tx) = tx {
                    let _ = tx.send(());
                }
                Ok(())
            })),
        )
        .is_ok()
    }
}

/// Efface le stockage d'un site (DevTools : Storage.clearDataForOrigin, valable pour tout le profil).
unsafe fn drop_storage(w: &ICoreWebView2, host: &str, tx: Option<mpsc::Sender<()>>) -> usize {
    let mut n = 0;
    for scheme in ["https", "http"] {
        let p = json!({"origin": format!("{scheme}://{host}"), "storageTypes": STORAGE}).to_string();
        let tx = tx.clone();
        let ok = unsafe {
            w.CallDevToolsProtocolMethod(
                w!("Storage.clearDataForOrigin"),
                &HSTRING::from(p),
                &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |_, _| {
                    if let Some(tx) = tx {
                        let _ = tx.send(());
                    }
                    Ok(())
                })),
            )
        };
        n += ok.is_ok() as usize;
    }
    n
}

/// How many leaks hold the password of each login of the vault as it is now, by its place in it: `seen` gives the
/// answer for each password (None: no answer). A login whose password was not asked is left out.
fn leaks(items: &[Value], seen: &[(String, Option<u64>)]) -> Value {
    let one = |(i, x): (usize, &Value)| {
        let r = seen.iter().find(|(p, _)| x["p"] == p.as_str())?.1;
        Some(r.map_or(json!({"i": i, "err": true}), |n| json!({"i": i, "n": n})))
    };
    items.iter().enumerate().filter_map(one).collect()
}

/// An extension as the profile of a container must have it: its folder, and whether its switch is on.
struct ExtState {
    id: String,
    dir: String,
    on: bool,
}

/// What `meta.json` says of the extensions `ids` (all of them: None). Its `on` is the state in the normal profile.
fn ext_states(meta: &Value, ids: Option<&[String]>) -> Vec<ExtState> {
    let wanted = |id: &String| ids.is_none_or(|l| l.contains(id));
    let list = meta.as_object().into_iter().flatten().filter(|(id, _)| wanted(id));
    list.filter_map(|(id, e)| Some(ExtState { id: id.clone(), dir: e["dir"].as_str()?.into(), on: e["on"] != false })).collect()
}

fn profile_of(w: &ICoreWebView2) -> Option<ICoreWebView2Profile7> {
    unsafe { w.cast::<ICoreWebView2_13>().ok()?.Profile().ok()?.cast().ok() }
}

/// Adds an extension to the profile of a container, switched on (it may have been there, off).
unsafe fn ext_add(p7: &ICoreWebView2Profile7, ext: &ExtState, proxy: &EventLoopProxy<Ev>) {
    let (id, p) = (ext.id.clone(), proxy.clone());
    let added = Box::new(move |_, e: Option<ICoreWebView2BrowserExtension>| {
        let Some(e) = e else { return Ok(()) };
        let mut on = BOOL(1);
        unsafe {
            e.IsEnabled(&mut on)?;
            if !on.as_bool() {
                e.Enable(true, &BrowserExtensionEnableCompletedHandler::create(Box::new(|_| Ok(()))))?;
            }
        }
        // (it takes a moment: the person may have switched it off, or removed it, since)
        let _ = p.send_event(Ev::Do(Box::new(move |app: &mut App| {
            if !app.ext_meta[id.as_str()].is_object() || app.ext_meta[id.as_str()]["on"] == false {
                app.conts_follow(&[id]);
            }
        })));
        Ok(())
    });
    let _ = unsafe { p7.AddBrowserExtension(&HSTRING::from(ext.dir.as_str()), &ProfileAddBrowserExtensionCompletedHandler::create(added)) };
}

/// Brings the extensions `want` of a container to their state, and takes those of `gone` out of it. The others are not
/// touched: the engine has some of its own.
unsafe fn ext_follow(p7: ICoreWebView2Profile7, want: Vec<ExtState>, gone: Vec<String>, proxy: &EventLoopProxy<Ev>) {
    let (p, proxy) = (p7.clone(), proxy.clone());
    let listed = Box::new(move |_, list: Option<ICoreWebView2BrowserExtensionList>| {
        let Some(l) = list else { return Ok(()) };
        let mut here = vec![];
        unsafe {
            let mut n = 0u32;
            l.Count(&mut n)?;
            for i in 0..n {
                let e = l.GetValueAtIndex(i)?;
                let (mut id, mut on) = (PWSTR::null(), BOOL(0));
                e.Id(&mut id)?;
                let id = webview2_com::take_pwstr(id);
                e.IsEnabled(&mut on)?;
                if gone.contains(&id) {
                    let _ = e.Remove(&BrowserExtensionRemoveCompletedHandler::create(Box::new(|_| Ok(()))));
                } else if let Some(w) = want.iter().find(|w| w.id == id)
                    && w.on != on.as_bool()
                {
                    let _ = e.Enable(w.on, &BrowserExtensionEnableCompletedHandler::create(Box::new(|_| Ok(()))));
                }
                here.push(id);
            }
            for w in want.iter().filter(|w| w.on && !here.contains(&w.id)) {
                ext_add(&p, w, &proxy);
            }
        }
        Ok(())
    });
    let _ = unsafe { p7.GetBrowserExtensions(&ProfileGetBrowserExtensionsCompletedHandler::create(listed)) };
}

impl App {
    /* ---------- #19 Conteneurs ---------- */
    pub fn conts(&self) -> Vec<Value> {
        self.cfg["contList"].as_array().cloned().unwrap_or_default()
    }

    pub fn cont_ok(&self, id: u32) -> bool {
        id > 0 && self.cfg["containers"] == true && self.conts().iter().any(|c| c["id"] == id)
    }

    /// Site toujours ouvert dans un conteneur (« Toujours ouvrir dans un conteneur »).
    pub fn cont_site(&self, url: &str) -> Option<u32> {
        if self.cfg["containers"] != true || !url.starts_with("http") {
            return None;
        }
        let h = import::host_of(url);
        let m = self.cfg["contSites"].as_object()?;
        m.iter().find(|(k, _)| h == **k || h.ends_with(&format!(".{k}"))).and_then(|(_, v)| v.as_u64()).map(|c| c as u32).filter(|c| self.cont_ok(*c))
    }

    /// Conteneur d'un nouvel onglet : demandé (lien ouvert depuis un conteneur, « ouvrir dans… »), site associé, ou celui de l'espace.
    pub fn cont_for(&mut self, url: Option<&str>) -> u32 {
        let asked = self.open_cont.take();
        if self.cfg["containers"] != true {
            return 0;
        }
        if let Some(c) = asked {
            return if self.cont_ok(c) { c } else { 0 };
        }
        if let Some(c) = url.and_then(|u| self.cont_site(u)) {
            return c;
        }
        if self.cfg["spaces"] == true {
            let c = self.spaces.iter().find(|s| s["id"] == self.x.space).and_then(|s| s["cont"].as_u64()).unwrap_or(0) as u32;
            if self.cont_ok(c) {
                return c;
            }
        }
        0
    }

    /// Les extensions installées sont ajoutées au profil d'un conteneur à sa première ouverture de la session ; celles
    /// que la personne a désactivées ou retirées n'y tournent pas non plus.
    pub fn cont_exts(&mut self, cont: u32, v: &WebView) {
        if !self.ext_on || !self.cont_ext.insert(cont) {
            return;
        }
        let Some(p7) = profile_of(&v.webview()) else { return };
        let (on, off): (Vec<ExtState>, Vec<ExtState>) = ext_states(&self.ext_meta, None).into_iter().partition(|e| e.on);
        unsafe {
            for e in on {
                ext_add(&p7, &e, &self.proxy);
            }
            if !off.is_empty() || !self.ext_gone.is_empty() {
                ext_follow(p7, off, self.ext_gone.clone(), &self.proxy);
            }
        }
    }

    /// The person switched the extensions `ids` on or off, or removed them (no longer in `meta.json`): the containers
    /// do the same, those with a page open now, the others at their next opening.
    pub fn conts_follow(&mut self, ids: &[String]) {
        let live: Vec<(u32, ICoreWebView2)> = self.profile_views().into_iter().filter(|(c, _)| *c > 0).collect();
        self.cont_ext.retain(|c| live.iter().any(|(l, _)| l == c));
        let gone: Vec<String> = ids.iter().filter(|id| !self.ext_meta[id.as_str()].is_object()).cloned().collect();
        for p7 in live.iter().filter_map(|(_, w)| profile_of(w)) {
            unsafe { ext_follow(p7, ext_states(&self.ext_meta, Some(ids)), gone.clone(), &self.proxy) };
        }
    }

    /// Données des conteneurs supprimés : effacées au démarrage suivant, avant que WebView2 n'ouvre les profils.
    /// WebView2 range le profil « plume-c<n> » dans EBWebView\WV2Profile_plume-c<n>.
    pub fn cont_gc(dir: &std::path::Path, cfg: &Value) {
        let ids: Vec<String> =
            cfg["contList"].as_array().map(|l| l.iter().filter_map(|c| c["id"].as_u64()).map(|i| format!("plume-c{i}")).collect()).unwrap_or_default();
        let Ok(rd) = std::fs::read_dir(dir.join("EBWebView")) else { return };
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            let p = n.strip_prefix("WV2Profile_").unwrap_or(&n);
            if p.starts_with("plume-c") && !ids.iter().any(|i| i == p) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }

    /// Rouvre l'onglet dans un autre conteneur (0 = sans conteneur) à la même place.
    pub fn reopen_in(&mut self, i: usize, cont: u32) {
        let Some(t) = self.tabs.get(i) else { return };
        if t.private || t.cont == cont {
            return;
        }
        let (u, pinned, group, oid) = (t.url.clone(), t.pinned, t.group, t.id);
        if u.is_empty() {
            // onglet vide : pas encore de page, on change simplement de conteneur
            self.tabs[i].cont = cont;
            self.push();
            return;
        }
        if i != self.active {
            self.activate(i);
        }
        self.open_cont = Some(cont);
        self.new_tab(Some(u), true, false);
        let j = self.active;
        self.tabs[j].pinned = pinned;
        self.tabs[j].group = group;
        if let Some(k) = self.idx(oid) {
            self.close_tab(k);
        }
        self.save();
        self.push();
    }

    /* ---------- #20 Effacer à la fermeture ---------- */
    /// Mémorise les sites visités (par conteneur) quand l'effacement est activé : leur stockage sera vidé.
    pub fn note_visit(&mut self, cont: u32, url: &str) {
        if self.clears_sites()
            && let Some(h) = visited_host(url)
            && self.visited.insert((cont, h))
        {
            self.save_visited();
        }
    }

    fn clears_sites(&self) -> bool {
        self.cfg["clearExit"] == true && self.cfg["clrStorage"] == true
    }

    /// The list of visited sites follows on the disk; no file when nothing has to be cleared.
    pub fn save_visited(&self) {
        let keep = strs(&self.cfg["clearKeep"]);
        let l: Vec<_> = self.visited.iter().filter(|(_, h)| self.clears_sites() && !kept(&keep, h)).collect();
        if l.is_empty() {
            let _ = std::fs::remove_file(tabs07::data_file(VISITED));
        } else {
            tabs07::save_json(VISITED, &json!(l));
        }
    }

    /// At the start: the sites that the last run could not clear (it did not close itself) are still to be cleared.
    pub fn load_visited(&mut self) {
        if self.clears_sites() {
            self.visited.extend(sites_of(&tabs07::load_json(VISITED, Value::Null)));
        } else {
            self.save_visited();
        }
    }

    /// Une WebView vivante par profil : l'interface pour le profil par défaut, un onglet pour chaque conteneur.
    pub fn profile_views(&self) -> Vec<(u32, ICoreWebView2)> {
        let mut out = vec![(0, self.ui.webview())];
        for t in self.every_tab() {
            if t.cont > 0
                && !t.private
                && !out.iter().any(|(c, _)| *c == t.cont)
                && let Some(v) = &t.view
            {
                out.push((t.cont, v.webview()));
            }
        }
        out
    }

    pub fn clear_on_exit(&mut self) {
        if self.cfg["clearExit"] != true {
            return;
        }
        self.window.set_visible(false); // la fenêtre disparaît tout de suite
        let plan = self.clear_plan();
        self.clear_now(&plan);
    }

    /// Ce que l'effacement à la fermeture doit retirer du moteur ; l'historique de Plume est vidé ici même.
    fn clear_plan(&mut self) -> Value {
        let c = &self.cfg;
        let keep = strs(&c["clearKeep"]);
        let (ck, ca, hi, st) = (c["clrCookies"] == true, c["clrCache"] == true, c["clrHist"] == true, c["clrStorage"] == true);
        // sites encore ouverts
        let open: Vec<(u32, String)> = self.every_tab().filter(|t| !t.private).filter_map(|t| Some((t.cont, visited_host(&t.url)?))).collect();
        if hi {
            self.history.retain(|h| kept(&keep, &import::host_of(h["u"].as_str().unwrap_or(""))));
            self.closed.clear();
            store::forget_backup();
        }
        let mut sites: Vec<(u32, String)> = self.visited.iter().cloned().chain(open).filter(|(_, h)| !kept(&keep, h)).collect();
        sites.sort();
        sites.dedup();
        json!({"ck": ck, "ca": ca, "hi": hi && keep.is_empty(), "st": st, "keep": keep, "sites": sites, "hosts": true,
               "conts": clear_conts(&self.cfg, cont_profile_exists)})
    }

    /// Plume Web did not close itself last time: what "clear when Plume closes" had to remove is removed now, before
    /// any page is loaded.
    pub fn clear_after_fall(&mut self, saved: &Value) {
        if self.cfg["clearExit"] == true {
            // (tabs that are not back, or not yet)
            self.visited.extend(session_sites(saved));
            let plan = self.clear_plan();
            self.clear_now(&plan);
        }
    }

    /// Windows closes the session: everything is on the disk within the moment it leaves; what must be cleared from
    /// the engine is written down for the next start.
    pub fn session_ends(&mut self) {
        if self.cfg["clearExit"] == true {
            let (history, closed) = (self.history.clone(), self.closed.clone());
            let plan = self.clear_plan();
            tabs07::save_json(PENDING, &plan);
            self.save();
            (self.history, self.closed) = (history, closed);
        } else {
            self.save();
        }
        self.ending = true; // (nothing else is saved over it, unless Windows stays)
    }

    /// Another program refused the shutdown: Plume Web goes on as before.
    pub fn session_goes_on(&mut self) {
        if std::mem::take(&mut self.ending) {
            let _ = std::fs::remove_file(tabs07::data_file(PENDING));
            self.save();
        }
    }

    /// "Clear browsing data": cookies, cache and the data of sites, of the normal profile and of every container.
    pub fn clear_everything(&mut self) {
        self.history.clear();
        self.closed.clear();
        self.visited.clear();
        self.save_visited();
        store::forget_backup();
        self.save();
        self.push_lists();
        let done = self.run_clear(&json!({"all": true, "conts": clear_conts(&self.cfg, cont_profile_exists)}));
        self.toast(if done { "cleared" } else { "si-err" });
    }

    fn clear_now(&mut self, plan: &Value) {
        if self.run_clear(plan) {
            let _ = std::fs::remove_file(tabs07::data_file(PENDING));
        } else {
            tabs07::save_json(PENDING, plan);
        }
        // done, or written down in the plan
        self.visited.clear();
        self.save_visited();
    }

    /// Au démarrage, avant toute page : un effacement à la fermeture qui n'avait pas fini est refait.
    pub fn clear_pending(&mut self) {
        let mut plan = tabs07::load_json(PENDING, Value::Null);
        if !plan.is_object() {
            return;
        }
        // (un conteneur supprimé depuis n'a plus de profil : cont_gc l'a effacé)
        let conts: Vec<u32> = plan["conts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| c.as_u64())
            .map(|c| c as u32)
            .filter(|c| self.cont_ok_any(*c) && cont_profile_exists(*c))
            .collect();
        plan["conts"] = json!(conts);
        if self.run_clear(&plan) {
            let _ = std::fs::remove_file(tabs07::data_file(PENDING));
        } else {
            self.visited.extend(plan_sites(&plan)); // (with those of this run, if another plan takes the place of this one)
        }
    }

    /// Le conteneur est encore dans la liste (activés ou non).
    fn cont_ok_any(&self, id: u32) -> bool {
        self.conts().iter().any(|c| c["id"] == id)
    }

    /// Efface ce que `plan` décrit dans le profil normal et dans chaque conteneur ; une vue cachée sert au conteneur
    /// qui n'a aucun onglet ouvert. True si tout a répondu dans le temps imparti (2,5 s).
    fn run_clear(&mut self, plan: &Value) -> bool {
        let keep = strs(&plan["keep"]);
        let (ck, ca, hi, st) = (plan["ck"] == true, plan["ca"] == true, plan["hi"] == true, plan["st"] == true);
        let sites = plan_sites(plan);
        let mut views = self.profile_views();
        let mut hidden: Vec<WebView> = vec![];
        let mut failed = false;
        for c in plan["conts"].as_array().into_iter().flatten().filter_map(|c| c.as_u64()).map(|c| c as u32) {
            if views.iter().any(|(v, _)| *v == c) {
                continue;
            }
            let rect = Rect { position: PhysicalPosition::new(0, 0).into(), size: PhysicalSize::new(1u32, 1u32).into() };
            let built = WebViewBuilder::new()
                .with_environment(self.env.clone())
                .with_profile_name(format!("plume-c{c}"))
                .with_url("about:blank")
                .with_bounds(rect)
                .with_visible(false)
                .build_as_child(&self.window);
            match built {
                Ok(v) => {
                    views.push((c, v.webview()));
                    hidden.push(v);
                }
                // the others are still cleared; this one again at the next start
                Err(_) => failed = true,
            }
        }
        let (tx, rx) = mpsc::channel();
        let mut n = 0;
        let everything = plan["all"] == true;
        for (cont, w) in views {
            unsafe {
                if everything {
                    let p2 = w.cast::<ICoreWebView2_13>().ok().and_then(|w| w.Profile().ok()).and_then(|p| p.cast::<ICoreWebView2Profile2>().ok());
                    let tx = tx.clone();
                    let started = p2.is_some_and(|p2| {
                        p2.ClearBrowsingDataAll(&ClearBrowsingDataCompletedHandler::create(Box::new(move |r| {
                            if r.is_ok() {
                                let _ = tx.send(());
                            }
                            Ok(())
                        })))
                        .is_ok()
                    });
                    n += started as usize;
                    failed |= !started;
                    continue;
                }
                if ck {
                    if drop_cookies(&w, "", keep.clone(), Some(tx.clone())) {
                        n += 1;
                    } else {
                        failed = true;
                    }
                }
                if st {
                    for (_, h) in sites.iter().filter(|(c, _)| *c == cont) {
                        let k = drop_storage(&w, h, Some(tx.clone()));
                        n += k;
                        failed |= k < 2;
                    }
                }
                // cache (pas de détail par site) et historique interne de WebView2
                let mut kinds = 0;
                if ca {
                    kinds |= COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE.0;
                }
                if hi {
                    kinds |= COREWEBVIEW2_BROWSING_DATA_KINDS_BROWSING_HISTORY.0;
                }
                if kinds != 0 {
                    let p2 = w.cast::<ICoreWebView2_13>().ok().and_then(|w| w.Profile().ok()).and_then(|p| p.cast::<ICoreWebView2Profile2>().ok());
                    let started = p2.is_some_and(|p2| {
                        let tx = tx.clone();
                        p2.ClearBrowsingData(
                            COREWEBVIEW2_BROWSING_DATA_KINDS(kinds),
                            &ClearBrowsingDataCompletedHandler::create(Box::new(move |_| {
                                let _ = tx.send(());
                                Ok(())
                            })),
                        )
                        .is_ok()
                    });
                    n += started as usize;
                    failed |= !started;
                }
            }
        }
        drop(tx);
        let all = pump_until(&rx, n, Instant::now() + Duration::from_millis(if everything { 10_000 } else { 2500 }));
        drop(hidden);
        all && !failed
    }

    /// Mode « dernier onglet du site » : le site est oublié dès que son dernier onglet se ferme.
    pub fn clear_if_last(&mut self, t: &Tab) {
        let c = &self.cfg;
        if c["clearExit"] != true || c["clearWhen"] != "lasttab" || t.private || !t.url.starts_with("http") {
            return;
        }
        let keep = strs(&c["clearKeep"]);
        let h = import::host_of(&t.url);
        if kept(&keep, &h) {
            return;
        }
        // (one site, with or without "www.": all of it goes when none of it is open)
        if self.every_tab().any(|x| x.cont == t.cont && import::host_of(&x.url) == h) {
            return;
        }
        let hosts = both_hosts(&h);
        let w = self.profile_views().into_iter().find(|(c, _)| *c == t.cont).map(|x| x.1).or_else(|| t.view.as_ref().map(|v| v.webview()));
        let Some(w) = w else { return };
        unsafe {
            for h in &hosts {
                if c["clrCookies"] == true {
                    drop_cookies(&w, &format!("https://{h}/"), keep.clone(), None);
                    drop_cookies(&w, &format!("http://{h}/"), keep.clone(), None);
                }
                if c["clrStorage"] == true {
                    drop_storage(&w, h, None);
                }
            }
        }
        let n = self.visited.len();
        self.visited.retain(|(c, v)| *c != t.cont || !hosts.contains(v));
        if self.visited.len() != n {
            self.save_visited();
        }
    }

    /* ---------- #21 Rapport de confidentialité ---------- */
    pub fn priv_report(&mut self) {
        let i = self.active;
        if self.cfg["privReport"] == true && self.tabs[i].url.starts_with("http") {
            self.asks.ask(self.tabs[i].id, "priv");
            self.eval_tab(i, "window.__plume&&__plume.report&&__plume.report()");
        }
    }

    /// Réponse de la page (domaines tiers, permissions) + traqueurs bloqués + nombre de cookies du site.
    pub fn priv_page(&mut self, i: usize, v: &Value) {
        let t = &self.tabs[i];
        let mut bl = t.bl.clone();
        bl.sort_by_key(|site| std::cmp::Reverse(site.1));
        // listes de la page : des textes, en nombre limité (une page qui envoie autre chose ne casse pas le panneau)
        let list = |x: &Value, n: usize| -> Vec<String> {
            x.as_array().into_iter().flatten().filter_map(|s| s.as_str()).take(n).map(|s| s.chars().take(255).collect()).collect()
        };
        let mut rep = json!({"id": t.id, "u": t.url, "https": t.url.starts_with("https://"), "blocked": t.blocked,
                             "bl": bl.iter().map(|(h, n)| json!([h, n])).collect::<Vec<_>>(), "third": list(&v["third"], 300), "perms": list(&v["perms"], 10), "cookies": Value::Null});
        let cm = t.view.as_ref().and_then(|w| unsafe { w.webview().cast::<ICoreWebView2_2>().ok()?.CookieManager().ok() });
        let Some(cm) = cm else { return self.js(&format!("privRep({rep})")) };
        let p = self.proxy.clone();
        unsafe {
            let _ = cm.GetCookies(
                &HSTRING::from(t.url.as_str()),
                &GetCookiesCompletedHandler::create(Box::new(move |_, list| {
                    let mut n = 0u32;
                    if let Some(l) = list {
                        l.Count(&mut n)?;
                    }
                    rep["cookies"] = json!(n);
                    let _ = p.send_event(Ev::Do(Box::new(move |app: &mut App| app.js(&format!("privRep({rep})")))));
                    Ok(())
                })),
            );
        }
    }

    /* ---------- #22 Générateur et audit, #23 fuites ---------- */
    pub fn pw_generate(&self) -> String {
        let c = &self.cfg;
        pwgen::generate(c["pwLen"].as_u64().unwrap_or(20) as usize, c["pwSym"] != false, c["pwDigits"] != false, c["pwPhrase"] == true)
    }

    /// Formulaire d'inscription repéré dans la page : barre « Utiliser un mot de passe solide ».
    pub fn pw_offer(&mut self, i: usize) {
        if self.cfg["pwgen"] != true || self.cfg["pwOffer"] != true || self.tabs[i].private || self.tabs[i].info.is_some() {
            return;
        }
        let pw = self.pw_generate();
        self.tabs[i].info = Some(json!({"k": "gen", "pw": pw}));
        if i == self.active {
            self.push();
        }
    }

    pub fn pw_audit(&self) {
        if !self.vault.unlocked() {
            return;
        }
        let a = pwgen::audit(&self.vault.items);
        let item = |k: &Value| {
            let k = k.as_u64().unwrap_or(0) as usize;
            let x = &self.vault.items[k];
            json!({"i": k, "o": x["o"], "u": x["u"]})
        };
        let weak: Vec<Value> = a["weak"].as_array().map(|l| l.iter().map(item).collect()).unwrap_or_default();
        let reused: Vec<Vec<Value>> = a["reused"]
            .as_array()
            .map(|g| g.iter().map(|l| l.as_array().map(|l| l.iter().map(item).collect()).unwrap_or_default()).collect())
            .unwrap_or_default();
        self.js(&format!("pwAuditRes({})", json!({"weak": weak, "reused": reused, "n": a["n"]})));
    }

    /// Vérifie tout le coffre auprès de Have I Been Pwned (k-anonymat), hors du fil de l'interface.
    pub fn pw_hibp_all(&self) {
        if self.cfg["hibp"] != true || !self.vault.unlocked() {
            return self.js("pwBreach(null)"); // le bouton ne reste pas « en cours »
        }
        let mut pws: Vec<String> = self.vault.items.iter().map(|x| str_of(&x["p"])).filter(|p| !p.is_empty()).collect();
        pws.sort();
        pws.dedup();
        let p = self.proxy.clone();
        let wid = self.wid;
        std::thread::spawn(move || {
            let mut seen: Vec<(String, Option<u64>)> = pws.into_iter().map(|p| (p, None)).collect();
            for (pw, n) in &mut seen {
                *n = pwgen::hibp_check(pw).ok();
            }
            let _ = p.send_event(Ev::Do(Box::new(move |app: &mut App| {
                // (the vault may have changed, or closed, while the answers came)
                let res = if app.vault.unlocked() { leaks(&app.vault.items, &seen) } else { Value::Null };
                seen.iter_mut().for_each(|s| zeroize::Zeroize::zeroize(&mut s.0));
                app.focus_win(wid);
                app.js(&format!("pwBreach({res})"));
            })));
        });
    }

    /// Vérification automatique d'un mot de passe qu'on vient d'enregistrer.
    pub fn pw_hibp_one(&self, pw: &str) {
        if self.cfg["hibp"] != true || self.cfg["hibpAuto"] != true || pw.is_empty() {
            return;
        }
        let pw = pw.to_string();
        let p = self.proxy.clone();
        std::thread::spawn(move || {
            if let Ok(n) = pwgen::hibp_check(&pw)
                && n > 0
            {
                let _ = p.send_event(Ev::Do(Box::new(move |app: &mut App| app.js(&format!("toast('pw-breached',{{n:{n}}})")))));
            }
        });
    }

    /* ---------- #24 Windows Hello ---------- */
    pub fn hello_ready(&self) -> bool {
        self.cfg["hello"] == true && self.vault.hello_path().exists()
    }

    /// Réglage activé : protège une copie de la clé du coffre avec Windows Hello (coffre ouvert nécessaire).
    pub fn hello_toggle(&mut self) {
        let path = self.vault.hello_path();
        if self.cfg["hello"] != true {
            let _ = std::fs::remove_file(&path);
            self.push();
            return;
        }
        let Some(key) = self.vault.key() else {
            self.cfg["hello"] = json!(false);
            self.toast(if self.vault.exists() { "hello-unlock" } else { "hello-novault" });
            self.save();
            self.push();
            return;
        };
        let p = self.proxy.clone();
        std::thread::spawn(move || {
            let r = if hello::supported() { hello::enable(&path, key) } else { Err("unsupported".into()) };
            let _ = p.send_event(Ev::Do(Box::new(move |app: &mut App| {
                match r {
                    Ok(()) => app.toast("hello-on"),
                    Err(e) => {
                        app.cfg["hello"] = json!(false);
                        app.toast(if e == "unsupported" {
                            "hello-unsupported"
                        } else if e == "canceled" {
                            "hello-canceled"
                        } else {
                            "hello-failed"
                        });
                        app.save();
                    }
                }
                app.push();
            })));
        });
    }

    /// Déverrouillage du coffre par Windows Hello (PIN, empreinte, visage). `saves` : voir `after_unlock`.
    pub fn hello_unlock(&mut self, saves: bool) {
        if !self.hello_ready() || self.vault.unlocked() || self.hello_busy {
            return;
        }
        self.hello_busy = true;
        let path = self.vault.hello_path();
        let p = self.proxy.clone();
        std::thread::spawn(move || {
            let r = hello::unlock(&path);
            let _ = p.send_event(Ev::Do(Box::new(move |app: &mut App| {
                app.hello_busy = false;
                let r = r.and_then(|k| app.vault.unlock_with_key(k));
                match &r {
                    Ok(()) => app.after_unlock(saves),
                    Err(e) if e == "canceled" => {}
                    Err(_) => app.toast("hello-failed"),
                }
                app.js(&format!("vaultRes({})", json!({"ok": r.is_ok(), "err": r.err(), "hello": true})));
                app.push_vault();
                app.push();
            })));
        });
    }

    /// Mode « avant chaque remplissage » : Windows Hello confirme la présence avant de remplir. true = remplissage différé.
    /// Le remplissage reste lié au document qui l'a demandé (`url`, `nav`) : si l'onglet a changé de document pendant
    /// la confirmation, rien n'est rempli. Le message de Windows Hello nomme le site.
    pub fn hello_gate(&mut self, i: usize, item: &Value, url: &str, nav: u64, frame: Option<crate::frames::FrameAt>) -> bool {
        if self.cfg["hello"] != true || self.cfg["helloEach"] != "each" || !self.hello_ready() {
            return false;
        }
        let (id, item, url) = (self.tabs[i].id, item.clone(), url.to_string());
        let hwnd = self.window.hwnd();
        let site = site07::origin(&url).unwrap_or_else(|| import::host_of(&url));
        let msg = crate::i18n::trf("Plume: fill in your password on {site}", &[("site", &site)]);
        let p = self.proxy.clone();
        std::thread::spawn(move || {
            let ok = hello::verify(HWND(hwnd as _), &msg);
            let _ = p.send_event(Ev::Do(Box::new(move |app: &mut App| {
                if ok
                    && app.focus_tab(id)
                    && let Some(i) = app.idx(id)
                {
                    app.fill_now(i, &item, &url, nav, frame);
                }
            })));
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_container_never_takes_the_number_of_another() {
        let list = [json!({"id": 1}), json!({"id": 2})];
        assert_eq!(cont_number(&[], 0, |_| false), 1);
        assert_eq!(cont_number(&list, 0, |_| false), 3);
        assert_eq!(cont_number(&list, 5, |_| false), 6, "3 to 5 were given, then deleted");
        assert_eq!(cont_number(&list, 0, |n| n == 3 || n == 4), 5, "their data is still on the disk");
    }

    #[test]
    fn keep_list_matches_subdomains() {
        let k = vec!["example.com".to_string(), "www.bank.fr".to_string()];
        assert!(kept(&k, "example.com") && kept(&k, ".example.com") && kept(&k, "mail.example.com") && kept(&k, "bank.fr"));
        assert!(kept(&["localhost".to_string()], "localhost:4820"));
        assert!(!kept(&k, "notexample.com") && !kept(&k, "example.org") && !kept(&[], "example.com"));
    }

    #[test]
    fn a_container_takes_the_state_of_each_extension() {
        let m = json!({"aa": {"dir": "C:/x/aa"}, "bb": {"dir": "C:/x/bb", "on": false}, "cc": {"dir": "C:/x/cc", "on": true}, "dd": {"on": true}});
        let s = |ids: Option<&[String]>| ext_states(&m, ids).into_iter().map(|e| (e.id, e.on)).collect::<Vec<_>>();
        assert_eq!(s(None), [("aa".to_string(), true), ("bb".into(), false), ("cc".into(), true)]);
        assert_eq!(s(Some(&["bb".into(), "gone".into()])), [("bb".to_string(), false)]);
        assert!(ext_states(&Value::Null, None).is_empty());
    }

    #[test]
    fn leaks_follow_the_logins_when_the_vault_changes() {
        let l = |u: &str, p: &str| json!({"o": "a.example", "u": u, "p": p});
        let seen = [("aaa".to_string(), Some(0)), ("leaked".to_string(), Some(7)), ("zzz".to_string(), None)];
        assert_eq!(leaks(&[l("1", "aaa"), l("2", "leaked"), l("3", "zzz")], &seen), json!([{"i": 0, "n": 0}, {"i": 1, "n": 7}, {"i": 2, "err": true}]));
        // the first one was deleted during the check, another was added
        assert_eq!(leaks(&[l("2", "leaked"), l("3", "zzz"), l("4", "new")], &seen), json!([{"i": 0, "n": 7}, {"i": 1, "err": true}]));
        assert_eq!(leaks(&[], &seen), json!([]));
    }

    /// The storage of a site is kept by its exact address: "www." and the port are part of it.
    #[test]
    fn what_is_cleared_is_what_was_visited() {
        assert_eq!(visited_host("https://www.A.example:8443/x?y").as_deref(), Some("www.a.example:8443"));
        assert_eq!(visited_host("https://user:pw@a.example/").as_deref(), Some("a.example"));
        assert_eq!(visited_host("http://127.0.0.1:81/").as_deref(), Some("127.0.0.1:81"));
        for u in ["", "about:blank", "plume://settings", "file:///C:/x", "httpx://a"] {
            assert_eq!(visited_host(u), None, "{u}");
        }
        assert_eq!(both_hosts("a.example:8443"), ["a.example:8443", "www.a.example:8443"]);
        for one in ["localhost:3000", "127.0.0.1:81", "[::1]:80"] {
            assert_eq!(both_hosts(one), [one]);
        }
        // a plan of this version, and one that 2.3 left
        let s = |v: &[(u32, &str)]| v.iter().map(|(c, h)| (*c, h.to_string())).collect::<Vec<_>>();
        assert_eq!(plan_sites(&json!({"sites": [[0, "www.a.example"], [2, "b.example"]], "hosts": true})), s(&[(0, "www.a.example"), (2, "b.example")]));
        assert_eq!(plan_sites(&json!({"sites": [[1, "a.example"], [0, "localhost"]]})), s(&[(1, "a.example"), (1, "www.a.example"), (0, "localhost")]));
        assert!(plan_sites(&json!({"sites": [["x", "a"], [0], [0, ""], 3]})).is_empty() && plan_sites(&Value::Null).is_empty());
        // the keep list does not look at "www."
        assert!(kept(&["a.example".to_string()], "www.a.example:8443"));
        // a session whose tabs are not back
        let saved = json!({"session": [{"u": "https://www.a.example/x"}, {"u": "plume://settings"}], "windows": [{"session": [{"u": "http://b.example/", "c": 3}]}, {}]});
        assert_eq!(session_sites(&saved), s(&[(0, "www.a.example"), (3, "b.example")]));
        assert!(session_sites(&Value::Null).is_empty());
    }

    /// Clearing at exit covers every container whose profile exists, not only those with a page open now.
    #[test]
    fn clearing_covers_every_container_that_exists() {
        let cfg = json!({"contList": [{"id": 1, "name": "Work"}, {"id": 2, "name": "Bank"}, {"id": 3, "name": "Never used"}]});
        assert_eq!(clear_conts(&cfg, |i| i != 3), vec![1, 2]);
        assert!(clear_conts(&json!({}), |_| true).is_empty());
    }

    #[test]
    fn deleted_container_profiles_are_removed() {
        let d = std::env::temp_dir().join(format!("plume-gc-{}", std::process::id()));
        for n in ["Default", "WV2Profile_plume-c1", "WV2Profile_plume-c2", "WV2Profile_other"] {
            std::fs::create_dir_all(d.join("EBWebView").join(n)).unwrap();
        }
        App::cont_gc(&d, &json!({"contList": [{"id": 1, "name": "Work"}]}));
        let mut left: Vec<String> = std::fs::read_dir(d.join("EBWebView")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        left.sort();
        assert_eq!(left, ["Default", "WV2Profile_other", "WV2Profile_plume-c1"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn doh_config_and_local_state() {
        let mut c = json!({"doh": true, "dohProv": "cloudflare", "dohMode": "strict", "dohUrl": ""});
        assert_eq!(doh_config(&c), Some(("secure", "https://cloudflare-dns.com/dns-query".to_string())));
        c["dohMode"] = json!("auto");
        assert_eq!(doh_config(&c).unwrap().0, "automatic");
        c["dohMode"] = json!("strict");
        c["dohProv"] = json!("custom");
        assert!(doh_config(&c).is_none(), "adresse personnalisée vide");
        c["dohUrl"] = json!("http://dns.example/dns-query");
        assert!(doh_config(&c).is_none(), "pas de HTTPS");
        c["dohUrl"] = json!("https://dns.example/dns-query{?dns}");
        assert_eq!(doh_config(&c).unwrap().1, "https://dns.example/dns-query{?dns}");

        // « Local State » : le réglage est ajouté sans toucher au reste, puis retiré quand on désactive
        let d = std::env::temp_dir().join(format!("plume-doh-{}", std::process::id()));
        std::fs::create_dir_all(d.join("EBWebView")).unwrap();
        let ls = d.join("EBWebView").join("Local State");
        std::fs::write(&ls, r#"{"browser":{"x":1}}"#).unwrap();
        doh_prefs(&d, &c);
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&ls).unwrap()).unwrap();
        assert_eq!(v["browser"]["x"], 1);
        assert_eq!(v["dns_over_https"], json!({"mode": "secure", "templates": "https://dns.example/dns-query{?dns}"}));
        c["doh"] = json!(false);
        doh_prefs(&d, &c);
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&ls).unwrap()).unwrap();
        assert!(v.get("dns_over_https").is_none() && v["browser"]["x"] == 1);
        let _ = std::fs::remove_dir_all(&d);
    }
}
