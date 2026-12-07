// Plume 1.3 · Panneau du site (icône à gauche de l'adresse) : connexion, autorisations, cookies et données, à propos.
// Les choix durables sont ceux du profil WebView2 de l'onglet (profil normal, conteneur ou fenêtre privée) :
// Plume n'en garde aucune copie. Le moteur pose lui-même la question la première fois.
use super::*;
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, DevToolsProtocolEventReceivedEventHandler, ExecuteScriptCompletedHandler, GetCookiesCompletedHandler,
    GetNonDefaultPermissionSettingsCompletedHandler, PermissionRequestedEventHandler, ServerCertificateErrorDetectedEventHandler,
    SetPermissionStateCompletedHandler,
};

/// Autorisations exposées par WebView2 (COREWEBVIEW2_PERMISSION_KIND, 1 à 12) et leur nom dans l'interface.
const KINDS: [&str; 12] = ["mic", "cam", "geo", "notif", "sensors", "clip", "multidl", "files", "autoplay", "fonts", "midi", "windows"];

/// Stockage d'un site effacé avec ses cookies.
const STORES: &str = "local_storage,indexeddb,websql,service_workers,cache_storage,file_systems,shader_cache,interest_groups,shared_storage,storage_buckets";

/// État de sécurité suivi pendant que le panneau est ouvert : (récepteur, jeton, page).
type SecWatch = (ICoreWebView2DevToolsProtocolEventReceiver, i64, ICoreWebView2);
thread_local! {
    static SEC: RefCell<Option<SecWatch>> = const { RefCell::new(None) };
}

fn kind_name(k: i32) -> Option<&'static str> {
    usize::try_from(k - 1).ok().and_then(|i| KINDS.get(i).copied())
}

fn kind_id(name: &str) -> Option<i32> {
    KINDS.iter().position(|k| *k == name).map(|i| i as i32 + 1)
}

/// Origine d'une page web (« https://exemple.fr », « http://localhost:3000 ») ; None pour tout le reste
/// (fichier, page interne, article enregistré).
pub fn origin(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    let def = match scheme.as_str() {
        "https" => ":443",
        "http" => ":80",
        _ => return None,
    };
    let a = rest.split(['/', '?', '#', '\\']).next().unwrap_or("");
    let a = a.rsplit_once('@').map_or(a, |(_, h)| h).to_ascii_lowercase();
    let a = a.strip_suffix(def).unwrap_or(&a);
    if a.is_empty() || a == "reading.plume" || a.contains(|c: char| c.is_whitespace() || c.is_control()) {
        return None;
    }
    Some(format!("{scheme}://{a}"))
}

/// Nom du site d'une origine, sans le port.
fn bare_host(origin: &str) -> &str {
    let a = origin.split_once("://").map_or(origin, |(_, a)| a);
    if a.starts_with('[') { a.split_inclusive(']').next().unwrap_or(a) } else { a.split(':').next().unwrap_or(a) }
}

/// Ce cookie est-il envoyé à ce site ? « .exemple.fr » vaut pour les sous-domaines, « exemple.fr » pour ce site seulement.
pub fn cookie_for(domain: &str, host: &str) -> bool {
    let (d, h) = (domain.to_ascii_lowercase(), host.to_ascii_lowercase());
    match d.strip_prefix('.') {
        Some(p) => !p.is_empty() && (h == p || h.ends_with(&format!(".{p}"))),
        None => !d.is_empty() && h == d,
    }
}

unsafe fn wide(get: impl FnOnce(*mut PWSTR) -> Result<()>) -> String {
    let mut s = PWSTR::null();
    match get(&mut s) {
        Ok(()) => webview2_com::take_pwstr(s),
        Err(_) => String::new(),
    }
}

fn profile4(w: &ICoreWebView2) -> Option<ICoreWebView2Profile4> {
    unsafe { w.cast::<ICoreWebView2_13>().ok()?.Profile().ok()?.cast().ok() }
}

/// Appel DevTools dont la réponse (JSON, Null si refusé) est rendue à `done`, sur le fil de l'interface.
unsafe fn cdp(w: &ICoreWebView2, method: &str, params: Value, done: impl FnOnce(Value) + 'static) {
    unsafe {
        let mut done = Some(done);
        let _ = w.CallDevToolsProtocolMethod(
            &HSTRING::from(method),
            &HSTRING::from(params.to_string()),
            &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |r, out| {
                let v = if r.is_ok() { serde_json::from_str(&out).unwrap_or(Value::Null) } else { Value::Null };
                if let Some(f) = done.take() {
                    f(v);
                }
                Ok(())
            })),
        );
    }
}

/// La personne vient-elle d'agir dans la page (vrai clic, vraie touche : « activation » de Chromium, environ 5 s) ?
/// Lu dans un monde isolé créé par Plume : la page ne peut ni le voir ni changer ce qu'il lit (ses propres scripts,
/// et page.js, tournent dans un autre monde). `done(false)` si la réponse manque.
pub unsafe fn user_active(w: &ICoreWebView2, done: impl FnOnce(bool) + 'static) {
    let (w2, w3) = (w.clone(), w.clone());
    unsafe {
        cdp(w, "Page.getFrameTree", json!({}), move |t| {
            let Some(fid) = t["frameTree"]["frame"]["id"].as_str().map(String::from) else { return done(false) };
            cdp(&w2, "Page.createIsolatedWorld", json!({"frameId": fid, "worldName": "plume-gesture"}), move |r| {
                let Some(ctx) = r["executionContextId"].as_i64() else { return done(false) };
                let q = json!({"expression": "navigator.userActivation.isActive", "contextId": ctx, "returnByValue": true});
                cdp(&w3, "Runtime.evaluate", q, move |e| done(e["result"]["value"] == true));
            });
        });
    }
}

/// Tous les cookies du profil qui seraient envoyés à ce site : (liste, gestionnaire).
unsafe fn cookies_of(
    w: &ICoreWebView2,
    origin: &str,
    done: impl FnOnce(&ICoreWebView2CookieManager, Vec<(ICoreWebView2Cookie, String, String)>) + 'static,
) -> bool {
    unsafe {
        let Ok(cm) = w.cast::<ICoreWebView2_2>().and_then(|w2| w2.CookieManager()) else { return false };
        let (cm2, host) = (cm.clone(), bare_host(origin).to_string());
        let mut done = Some(done);
        cm.GetCookies(
            w!(""),
            &GetCookiesCompletedHandler::create(Box::new(move |_, list| {
                let mut out = vec![];
                if let Some(l) = list {
                    let mut n = 0u32;
                    l.Count(&mut n)?;
                    for j in 0..n {
                        let Ok(ck) = l.GetValueAtIndex(j) else { continue };
                        let d = wide(|p| ck.Domain(p));
                        if cookie_for(&d, &host) {
                            let name = wide(|p| ck.Name(p));
                            out.push((ck, name, d));
                        }
                    }
                }
                if let Some(f) = done.take() {
                    f(&cm2, out);
                }
                Ok(())
            })),
        )
        .is_ok()
    }
}

/// Branché sur chaque onglet : ce que la page demande (le moteur pose la question) et les certificats refusés.
pub unsafe fn hook_site(core: &ICoreWebView2, id: u32, proxy: &EventLoopProxy<Ev>) -> Result<()> {
    unsafe {
        let mut tok = 0i64;
        let p = proxy.clone();
        core.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(a) = args else { return Ok(()) };
                let mut k = COREWEBVIEW2_PERMISSION_KIND::default();
                a.PermissionKind(&mut k)?;
                if let (Some(o), Some(_)) = (origin(&wide(|s| a.Uri(s))), kind_name(k.0)) {
                    let _ = p.send_event(Ev::Do(Box::new(move |app: &mut App| app.si_asked(id, o, k.0))));
                }
                Ok(()) // état laissé tel quel : le moteur demande à l'utilisateur et retient sa réponse
            })),
            &mut tok,
        )?;
        if let Ok(c14) = core.cast::<ICoreWebView2_14>() {
            let p = proxy.clone();
            c14.add_ServerCertificateErrorDetected(
                &ServerCertificateErrorDetectedEventHandler::create(Box::new(move |_, args| {
                    let Some(a) = args else { return Ok(()) };
                    if let Some(o) = origin(&wide(|s| a.RequestUri(s))) {
                        let _ = p.send_event(Ev::Do(Box::new(move |app: &mut App| app.si_cert(id, o))));
                    }
                    Ok(()) // action par défaut : page d'avertissement du moteur
                })),
                &mut tok,
            )?;
        }
        Ok(())
    }
}

/// Le panneau ne suit plus l'état de sécurité de la page.
fn sec_stop() {
    if let Some((r, tok, w)) = SEC.with(|s| s.borrow_mut().take()) {
        unsafe {
            let _ = r.remove_DevToolsProtocolEventReceived(tok);
            cdp(&w, "Security.disable", json!({}), |_| {});
        }
    }
}

impl App {
    /// Page dont le profil sert à lire et à changer les choix du site ; None si l'onglet privé n'a plus de page.
    fn si_core(&self, id: u32) -> Option<ICoreWebView2> {
        match self.idx(id).map(|i| &self.tabs[i]) {
            Some(t) => match &t.view {
                Some(v) => Some(v.webview()),
                None if t.private => None,
                None => self.profile_views().into_iter().find(|(c, _)| *c == t.cont).map(|x| x.1),
            },
            None => (!self.private_win).then(|| self.ui.webview()),
        }
    }

    fn si_send(&self, v: Value) {
        self.js(&format!("window.siData&&siData({v})"));
    }

    /// Réponse asynchrone : rendue à la fenêtre de l'onglet, s'il existe toujours.
    fn si_later(&self, id: u32) -> impl Fn(Value) + Clone + 'static {
        let (p, wid) = (self.proxy.clone(), self.wid);
        move |v: Value| {
            let _ = p.send_event(Ev::Do(Box::new(move |app: &mut App| {
                if app.focus_tab(id) || app.focus_win(wid) {
                    app.si_send(v);
                }
            })));
        }
    }

    /// Autorisation demandée par la page : sa ligne apparaît dans le panneau, jusqu'à ce que l'onglet change de site.
    pub fn si_asked(&mut self, id: u32, o: String, kind: i32) {
        if !self.focus_tab(id) {
            return;
        }
        let Some(i) = self.idx(id) else { return };
        let t = &mut self.tabs[i];
        if !t.asked.iter().any(|(a, k)| *a == o && *k == kind) {
            t.asked.push((o, kind));
            if t.asked.len() > 40 {
                t.asked.remove(0);
            }
        }
        if i == self.active {
            self.si_perms(id, None);
        }
    }

    pub fn si_cert(&mut self, id: u32, o: String) {
        if !self.focus_tab(id) {
            return;
        }
        if let Some(i) = self.idx(id)
            && self.tabs[i].bad_cert.as_deref() != Some(o.as_str())
        {
            self.tabs[i].bad_cert = Some(o);
            self.push();
        }
    }

    /// L'onglet change de site : ce que l'ancien site a demandé n'est plus montré.
    pub fn si_moved(&mut self, i: usize, url: &str) {
        let o = origin(url).unwrap_or_default();
        let t = &mut self.tabs[i];
        t.asked.retain(|(a, _)| *a == o);
        if t.bad_cert.as_deref().is_some_and(|c| c != o) {
            t.bad_cert = None;
        }
    }

    /// Autorisations d'une origine (celle de l'onglet par défaut) : réglées dans le profil, et demandées par la page.
    fn si_perms(&self, id: u32, o: Option<String>) {
        let i = self.idx(id);
        let o = o.or_else(|| i.and_then(|i| origin(&self.tabs[i].url)));
        let Some(o) = o else { return };
        let asked: Vec<&str> = i.map(|i| self.tabs[i].asked.iter().filter(|a| a.0 == o).filter_map(|a| kind_name(a.1)).collect()).unwrap_or_default();
        let base = json!({"id": id, "o": o, "asked": asked});
        let out = self.si_later(id);
        let Some(p4) = self.si_core(id).as_ref().and_then(profile4) else {
            let mut v = base;
            v["perms"] = Value::Null;
            return self.si_send(v);
        };
        unsafe {
            let _ = p4.GetNonDefaultPermissionSettings(&GetNonDefaultPermissionSettingsCompletedHandler::create(Box::new(move |_, list| {
                let mut v = base.clone();
                let mut m = serde_json::Map::new();
                for (k, uri, st) in settings_of(list)? {
                    if uri == o {
                        m.insert(k.into(), json!(st));
                    }
                }
                v["perms"] = Value::Object(m);
                out(v);
                Ok(())
            })));
        }
    }

    /// Tous les sites qui ont un choix dans le profil de cet onglet.
    fn si_all(&self, id: u32) {
        let out = self.si_later(id);
        let Some(p4) = self.si_core(id).as_ref().and_then(profile4) else { return self.si_send(json!({"id": id, "all": []})) };
        unsafe {
            let _ = p4.GetNonDefaultPermissionSettings(&GetNonDefaultPermissionSettingsCompletedHandler::create(Box::new(move |_, list| {
                let l: Vec<Value> = settings_of(list)?.into_iter().map(|(k, o, s)| json!([o, k, s])).collect();
                out(json!({"id": id, "all": l}));
                Ok(())
            })));
        }
    }

    /// Choix d'une autorisation : `v` = allow | deny | default (demander). `o` vide = le site de l'onglet.
    fn si_set(&mut self, id: u32, o: &str, sets: Vec<(i32, &'static str)>) {
        let o = if o.is_empty() { self.idx(id).and_then(|i| origin(&self.tabs[i].url)) } else { origin(o) };
        let (Some(o), Some(p4)) = (o, self.si_core(id).as_ref().and_then(profile4)) else { return };
        let n = std::rc::Rc::new(Cell::new(sets.len()));
        for (k, st) in sets {
            let state = match st {
                "allow" => COREWEBVIEW2_PERMISSION_STATE_ALLOW,
                "deny" => COREWEBVIEW2_PERMISSION_STATE_DENY,
                _ => COREWEBVIEW2_PERMISSION_STATE_DEFAULT,
            };
            let (p, wid, o2, n2) = (self.proxy.clone(), self.wid, o.clone(), n.clone());
            let done = move |ok: bool| {
                n2.set(n2.get().saturating_sub(1));
                let last = n2.get() == 0;
                let o2 = o2.clone();
                let _ = p.send_event(Ev::Do(Box::new(move |app: &mut App| {
                    if !(app.focus_tab(id) || app.focus_win(wid)) {
                        return;
                    }
                    if !ok {
                        app.js("toast('si-err')");
                    }
                    if last {
                        app.si_perms(id, Some(o2));
                        app.si_all(id);
                    }
                })));
            };
            let d2 = done.clone();
            unsafe {
                let r = p4.SetPermissionState(
                    COREWEBVIEW2_PERMISSION_KIND(k),
                    &HSTRING::from(o.as_str()),
                    state,
                    &SetPermissionStateCompletedHandler::create(Box::new(move |r| {
                        d2(r.is_ok());
                        Ok(())
                    })),
                );
                if r.is_err() {
                    done(false);
                }
            }
        }
    }

    /// « Réinitialiser les autorisations » : tout ce qui est réglé pour ce site redevient « demander ».
    fn si_reset(&mut self, id: u32, o: &str) {
        let o = if o.is_empty() { self.idx(id).and_then(|i| origin(&self.tabs[i].url)) } else { origin(o) };
        let (Some(o), Some(p4)) = (o, self.si_core(id).as_ref().and_then(profile4)) else { return };
        if let Some(i) = self.idx(id) {
            self.tabs[i].asked.retain(|a| a.0 != o);
        }
        let (p, wid) = (self.proxy.clone(), self.wid);
        unsafe {
            let _ = p4.GetNonDefaultPermissionSettings(&GetNonDefaultPermissionSettingsCompletedHandler::create(Box::new(move |_, list| {
                let sets: Vec<(i32, &'static str)> =
                    settings_of(list)?.into_iter().filter(|x| x.1 == o).filter_map(|x| Some((kind_id(x.0)?, "default"))).collect();
                let o = o.clone();
                let _ = p.send_event(Ev::Do(Box::new(move |app: &mut App| {
                    if app.focus_tab(id) || app.focus_win(wid) {
                        if sets.is_empty() {
                            app.si_perms(id, Some(o));
                        } else {
                            app.si_set(id, &o, sets);
                        }
                    }
                })));
                Ok(())
            })));
        }
    }

    /// Cookies (noms, jamais les valeurs) et place occupée par le site.
    fn si_data(&self, id: u32, o: Option<String>) {
        let Some(o) = o.or_else(|| self.idx(id).and_then(|i| origin(&self.tabs[i].url))) else { return };
        let Some(w) = self.si_core(id) else { return };
        let out = self.si_later(id);
        unsafe {
            let (o2, out2) = (o.clone(), out.clone());
            let sent = cookies_of(&w, &o, move |_, l| {
                let names: Vec<Value> = l.iter().take(120).map(|(_, n, d)| json!([n, d])).collect();
                out2(json!({"id": id, "o": o2, "cookies": l.len(), "names": names}));
            });
            if !sent {
                out(json!({"id": id, "o": o, "cookies": Value::Null}));
            }
            let (o2, w2) = (o.clone(), w.clone());
            cdp(&w, "Storage.getUsageAndQuota", json!({"origin": o}), move |u| {
                // le stockage local n'est pas compté par le moteur : on l'ajoute (deux octets par caractère)
                cdp(&w2, "DOMStorage.getDOMStorageItems", json!({"storageId": {"securityOrigin": o2, "isLocalStorage": true}}), move |l| {
                    let local: Option<usize> = l["entries"].as_array().map(|e| {
                        e.iter().flat_map(|kv| kv.as_array().into_iter().flatten()).map(|s| s.as_str().unwrap_or("").encode_utf16().count() * 2).sum()
                    });
                    let used = match (u["usage"].as_f64(), local) {
                        (None, None) => Value::Null,
                        (a, b) => json!(a.unwrap_or(0.0) + b.unwrap_or(0) as f64),
                    };
                    out(json!({"id": id, "o": o2, "bytes": used}));
                });
            });
        }
    }

    /// Cookies et données de ce site (et de lui seul) supprimés, dans le profil de l'onglet.
    fn si_clear(&mut self, id: u32, o: &str) {
        let o = if o.is_empty() { self.idx(id).and_then(|i| origin(&self.tabs[i].url)) } else { origin(o) };
        let (Some(o), Some(w)) = (o, self.si_core(id)) else { return };
        // le stockage de session vit dans la page
        if let Some(i) = self.idx(id)
            && origin(&self.tabs[i].url).as_deref() == Some(o.as_str())
        {
            self.eval_tab(i, "try{sessionStorage.clear()}catch(e){}");
        }
        let (p, wid) = (self.proxy.clone(), self.wid);
        unsafe {
            let (w2, o2) = (w.clone(), o.clone());
            cookies_of(&w, &o, move |cm, l| {
                for (ck, ..) in &l {
                    let _ = cm.DeleteCookie(ck);
                }
                let n = l.len();
                cdp(&w2, "Storage.clearDataForOrigin", json!({"origin": o2, "storageTypes": STORES}), move |r| {
                    let ok = !r.is_null();
                    let _ = p.send_event(Ev::Do(Box::new(move |app: &mut App| {
                        if app.focus_tab(id) || app.focus_win(wid) {
                            app.js(&format!("toast('{}',{{n:{n}}})", if ok { "si-cleared" } else { "si-err" }));
                            app.si_data(id, Some(o2));
                        }
                    })));
                });
            });
        }
    }

    /// Connexion : le moteur décrit le certificat et le chiffrement de la page (suivi tant que le panneau est ouvert).
    fn si_sec(&self, id: u32) {
        sec_stop();
        let Some(w) = self.idx(id).and_then(|i| self.tabs[i].view.as_ref()).map(|v| v.webview()) else { return };
        let out = self.si_later(id);
        unsafe {
            let Ok(r) = w.GetDevToolsProtocolEventReceiver(w!("Security.visibleSecurityStateChanged")) else { return };
            let mut tok = 0i64;
            let ok = r.add_DevToolsProtocolEventReceived(
                &DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |s, args| {
                    let (Some(s), Some(a)) = (s, args) else { return Ok(()) };
                    let v: Value = serde_json::from_str(&wide(|p| a.ParameterObjectAsJson(p))).unwrap_or_default();
                    let st = &v["visibleSecurityState"];
                    let c = &st["certificateSecurityState"];
                    // l'état décrit la page affichée à cet instant : son adresse part avec lui
                    out(json!({"id": id, "o": origin(&wide(|p| s.Source(p))), "sec": {
                        "state": st["securityState"], "issues": st["securityStateIssueIds"], "subject": c["subjectName"], "issuer": c["issuer"],
                        "from": c["validFrom"], "to": c["validTo"], "protocol": c["protocol"], "cipher": c["cipher"], "kx": c["keyExchangeGroup"],
                        "error": c["certificateNetworkError"], "weak": c["certificateHasWeakSignature"],
                        "obsolete": c["obsoleteSslProtocol"] == true || c["obsoleteSslCipher"] == true || c["obsoleteSslKeyExchange"] == true
                    }}));
                    Ok(())
                })),
                &mut tok,
            );
            if ok.is_ok() {
                SEC.with(|x| *x.borrow_mut() = Some((r, tok, w.clone())));
                cdp(&w, "Security.enable", json!({}), |_| {});
            }
        }
    }

    /// « À propos de cette page » : rien ne sort du PC, tout vient de la page et de l'historique de Plume.
    fn si_about(&self, id: u32) {
        let Some(i) = self.idx(id) else { return };
        let t = &self.tabs[i];
        let Some(o) = origin(&t.url) else { return };
        let mut v = json!({"id": id, "o": o});
        if t.private {
            v["seen"] = json!({"priv": true});
        } else {
            let one = self.history.iter().find(|h| h["u"] == t.url.as_str());
            let site: u64 = self
                .history
                .iter()
                .filter(|h| origin(h["u"].as_str().unwrap_or("")).as_deref() == Some(o.as_str()))
                .map(|h| h["c"].as_u64().unwrap_or(1))
                .sum();
            v["seen"] = json!({"page": one.map(|h| h["c"].as_u64().unwrap_or(1)).unwrap_or(0), "site": site});
        }
        let out = self.si_later(id);
        let Some(view) = &t.view else { return self.si_send(v) };
        let js = "(()=>{const d=document,m=Date.parse(d.lastModified);return{type:String(d.contentType||''),cs:String(d.characterSet||''),\
lang:String(d.documentElement&&d.documentElement.lang||'').slice(0,40),mod:m&&Date.now()-m>60000?m:0}})()";
        unsafe {
            let _ = view.webview().ExecuteScript(
                &HSTRING::from(js),
                &ExecuteScriptCompletedHandler::create(Box::new(move |_, r| {
                    let mut v = v.clone();
                    v["about"] = serde_json::from_str(&r).unwrap_or(Value::Null);
                    out(v);
                    Ok(())
                })),
            );
        }
    }

    pub fn on_ui_site(&mut self, c: &str, v: &Value) {
        let id = v["id"].as_u64().unwrap_or(0) as u32;
        let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
        let o = s("o");
        let some = |o: &str| if o.is_empty() { None } else { origin(o) };
        match c {
            "si-open" => {
                self.si_perms(id, None);
                self.si_data(id, None);
                self.si_sec(id);
            }
            "si-close" => {
                sec_stop();
                // choix changés : la page ne les voit qu'une fois rechargée
                if v["bar"] == true
                    && let Some(i) = self.idx(id)
                    && self.tabs[i].info.is_none()
                    && self.tabs[i].view.is_some()
                {
                    self.tabs[i].info = Some(json!({"k": "site"}));
                    self.push();
                }
            }
            "si-about" => self.si_about(id),
            "si-site" => {
                self.si_perms(id, some(&o));
                self.si_data(id, some(&o));
                self.si_all(id);
            }
            "si-all" => self.si_all(id),
            "si-set" => {
                let st = match s("v").as_str() {
                    "allow" => "allow",
                    "deny" => "deny",
                    _ => "default",
                };
                if let Some(k) = kind_id(&s("k")) {
                    self.si_set(id, &o, vec![(k, st)]);
                }
            }
            "si-reset" => self.si_reset(id, &o),
            "si-clear" => self.si_clear(id, &o),
            "si-reload" => {
                if let Some(w) = self.idx(id).and_then(|i| self.tabs[i].view.as_ref()) {
                    let _ = w.reload();
                }
            }
            _ => {}
        }
    }
}

/// Choix non par défaut d'un profil : (autorisation, origine, allow | deny). Seuls les sites web sont rendus.
fn settings_of(list: Option<ICoreWebView2PermissionSettingCollectionView>) -> Result<Vec<(&'static str, String, &'static str)>> {
    let mut out = vec![];
    let Some(l) = list else { return Ok(out) };
    unsafe {
        let mut n = 0u32;
        l.Count(&mut n)?;
        for j in 0..n {
            let Ok(x) = l.GetValueAtIndex(j) else { continue };
            let (mut k, mut st) = (COREWEBVIEW2_PERMISSION_KIND::default(), COREWEBVIEW2_PERMISSION_STATE_DEFAULT);
            x.PermissionKind(&mut k)?;
            x.PermissionState(&mut st)?;
            let uri = wide(|p| x.PermissionOrigin(p));
            let st = match st {
                COREWEBVIEW2_PERMISSION_STATE_ALLOW => "allow",
                COREWEBVIEW2_PERMISSION_STATE_DENY => "deny",
                _ => continue,
            };
            if let (Some(k), Some(o)) = (kind_name(k.0), origin(&uri)) {
                out.push((k, o, st));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origins() {
        assert_eq!(origin("https://Example.com/a?b#c").as_deref(), Some("https://example.com"));
        assert_eq!(origin("https://www.example.com:443/").as_deref(), Some("https://www.example.com"));
        assert_eq!(origin("http://example.com:80").as_deref(), Some("http://example.com"));
        assert_eq!(origin("https://example.com:80/").as_deref(), Some("https://example.com:80"));
        assert_eq!(origin("http://user:pw@localhost:3000/x@y").as_deref(), Some("http://localhost:3000"));
        assert_eq!(origin("http://[::1]:8080/").as_deref(), Some("http://[::1]:8080"));
        assert_eq!(origin("http://[::80]/").as_deref(), Some("http://[::80]"));
        for u in [
            "",
            "about:blank",
            "file:///C:/a.html",
            "plume://settings",
            "chrome-extension://abc/p.html",
            "https://reading.plume/a/",
            "https:///x",
            "data:text/html,x",
        ] {
            assert_eq!(origin(u), None, "{u}");
        }
        assert_eq!(bare_host("http://localhost:3000"), "localhost");
        assert_eq!(bare_host("http://[::1]:3000"), "[::1]");
    }

    #[test]
    fn cookies() {
        assert!(cookie_for("a.example.com", "a.example.com"));
        assert!(cookie_for(".example.com", "a.example.com"));
        assert!(cookie_for(".Example.com", "example.COM"));
        assert!(!cookie_for("example.com", "a.example.com")); // cookie réservé à example.com
        assert!(!cookie_for(".a.example.com", "example.com"));
        assert!(!cookie_for(".example.com", "badexample.com"));
        assert!(!cookie_for("b.example.com", "a.example.com"));
        assert!(!cookie_for("", "a.example.com"));
        assert!(!cookie_for(".", "a.example.com"));
    }

    #[test]
    fn kinds() {
        assert_eq!(kind_name(0), None);
        assert_eq!(kind_name(13), None);
        assert_eq!(kind_name(1), Some("mic"));
        assert_eq!(kind_id("cam"), Some(COREWEBVIEW2_PERMISSION_KIND_CAMERA.0));
        assert_eq!(kind_id("windows"), Some(COREWEBVIEW2_PERMISSION_KIND_WINDOW_MANAGEMENT.0));
        assert_eq!(kind_id("geo"), Some(COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION.0));
        assert_eq!(kind_id("autoplay"), Some(COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY.0));
        assert_eq!(kind_id("toString"), None);
    }
}
