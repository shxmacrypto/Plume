// Moteurs de recherche : l'adresse de chacun (modèle avec %s), le moteur personnalisé (validé ici comme dans
// l'interface, ui/feat_search.js), le moteur « Plume » (résultats DuckDuckGo aux couleurs de Plume, par les seuls
// paramètres d'adresse que DuckDuckGo documente) et l'encodage des mots cherchés.
//
// Compatibilité : la clé `search` garde ses anciennes valeurs (google, bing, ddg, brave, ecosia, qwant) ; une
// 1.9.0 qui lit une valeur nouvelle (startpage, mojeek, plume, custom) retombe sur Google, comme ici toute valeur
// inconnue ou tout moteur personnalisé invalide.
use serde_json::Value;

/// Moteurs intégrés : clé du réglage, modèle d'adresse (adresses officielles de chaque moteur).
pub const ENGINES: &[(&str, &str)] = &[
    ("google", "https://www.google.com/search?q=%s"),
    ("bing", "https://www.bing.com/search?q=%s"),
    ("ddg", "https://duckduckgo.com/?q=%s"),
    ("brave", "https://search.brave.com/search?q=%s"),
    ("ecosia", "https://www.ecosia.org/search?q=%s"),
    ("qwant", "https://www.qwant.com/?q=%s"),
    ("startpage", "https://www.startpage.com/sp/search?query=%s"),
    ("mojeek", "https://www.mojeek.com/search?q=%s"),
];

const GOOGLE: &str = "https://www.google.com/search?q=%s";
/// Longueur maximale d'une adresse de moteur personnalisé.
pub const MAX_LEN: usize = 2048;

/// Pourquoi une adresse de moteur personnalisé est refusée (mêmes codes que l'interface).
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Bad {
    Empty,
    Long,
    Space,
    Scheme,
    NoPlaceholder,
    Twice,
    Credentials,
    InHost,
}

/// Une adresse de moteur personnalisé est acceptée si : http ou https, un seul %s, placé après le nom du site,
/// ni identifiant ni mot de passe, ni espace ni caractère de contrôle.
pub fn check_custom(url: &str) -> Result<(), Bad> {
    let u = url.trim();
    if u.is_empty() {
        return Err(Bad::Empty);
    }
    if u.len() > MAX_LEN {
        return Err(Bad::Long);
    }
    if u.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(Bad::Space);
    }
    let low = u.to_ascii_lowercase();
    let rest = if let Some(r) = low.strip_prefix("https://") {
        r
    } else if let Some(r) = low.strip_prefix("http://") {
        r
    } else {
        return Err(Bad::Scheme);
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    // une barre oblique inverse : Chromium la lit comme « / », le nom du site finirait ailleurs que prévu
    if authority.contains('@') || authority.contains('\\') {
        return Err(Bad::Credentials);
    }
    match u.matches("%s").count() {
        0 => return Err(Bad::NoPlaceholder),
        1 => {}
        _ => return Err(Bad::Twice),
    }
    if authority.contains("%s") || authority.is_empty() || authority.starts_with(':') {
        return Err(Bad::InHost);
    }
    Ok(())
}

/// Les mots cherchés, encodés pour une adresse : seuls A-Z a-z 0-9 - _ . ~ restent tels quels, tout le reste en
/// %XX (UTF-8). L'espace devient « + » dans la partie requête (après « ? »), « %20 » ailleurs (dans un chemin,
/// « + » serait un vrai signe plus).
pub fn encode(q: &str, in_query: bool) -> String {
    let mut out = String::with_capacity(q.len() * 3);
    for b in q.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' if in_query => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// L'adresse de recherche : le premier %s du modèle remplacé par les mots encodés.
pub fn fill(template: &str, q: &str) -> String {
    match template.find("%s") {
        Some(i) => {
            let in_query = template[..i].contains('?');
            format!("{}{}{}", &template[..i], encode(q, in_query), &template[i + 2..])
        }
        None => format!("{template}{}", encode(q, true)),
    }
}

/// Une couleur « #rrggbb » sans le dièse, sinon le bleu de Plume.
fn hex6(c: &str) -> String {
    let h = c.trim().trim_start_matches('#');
    if h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()) { h.to_ascii_lowercase() } else { "0a84ff".into() }
}

/// Le moteur « Plume » : la page de résultats de DuckDuckGo dans les couleurs de Plume (sombre ou clair, accent),
/// uniquement par les paramètres d'adresse documentés par DuckDuckGo (duckduckgo.com/duckduckgo-help-pages/
/// settings/params). Ni publicité (k1) ni en-tête (ko) touchés : DuckDuckGo demande aux applications de les laisser.
pub fn plume_ddg(dark: bool, accent: &str) -> String {
    let a = hex6(accent);
    // kae thème, k7 fond, k8 texte, k9 liens, kaa liens visités, kj en-tête, kx adresses, kt police (e = Segoe UI)
    let (kae, bg, text, header, urls, visited) =
        if dark { ("d", "1c1c1e", "ebebf5", "262628", "98989f", "bf5af2") } else { ("-1", "f2f2f7", "1c1c1e", "f7f7f9", "6e6e73", "8944ab") };
    format!("https://duckduckgo.com/?q=%s&kae={kae}&k7={bg}&k8={text}&k9={a}&kaa={visited}&kj={header}&kx={urls}&kt=e")
}

/// Le modèle d'adresse du moteur choisi (`dark` et `accent` ne servent qu'au moteur Plume).
pub fn template(cfg: &Value, dark: bool, accent: &str) -> String {
    match cfg["search"].as_str().unwrap_or("google") {
        "plume" => plume_ddg(dark, accent),
        "custom" => {
            let u = cfg["searchUrl"].as_str().unwrap_or("").trim();
            if check_custom(u).is_ok() { u.to_string() } else { GOOGLE.to_string() }
        }
        k => ENGINES.iter().find(|e| e.0 == k).map_or(GOOGLE, |e| e.1).to_string(),
    }
}

/// Lu dans la page ouverte, sans aucune requête : son formulaire de recherche (GET), en modèle « {searchTerms} ».
/// La page peut le fausser : l'interface revérifie le modèle (search_pure.js, même site que la page) et la personne
/// le voit et l'enregistre elle-même dans les réglages.
const SITE_SEARCH_JS: &str = r#"(() => { try {
  const NAMES = /^(q|query|search|s|k|keyword|keywords|term|text|p|search_query|searchterm)$/i;
  const field = (f) => [...f.elements].find((e) => e.tagName === 'INPUT' && !e.disabled && e.name && (e.type === 'search' || (e.type === 'text' && NAMES.test(e.name))));
  const forms = [...document.forms].filter((f) => (f.getAttribute('method') || 'get').toLowerCase() === 'get' && field(f));
  const f = forms.find((f) => f.getAttribute('role') === 'search' || f.querySelector('input[type=search]')) || forms[0];
  if (!f) return null;
  const box = field(f), a = new URL(f.getAttribute('action') || location.href, location.href), parts = [];
  for (const e of f.elements) {
    if (!e.name || e.disabled) continue;
    if (e === box) parts.push(encodeURIComponent(e.name) + '={searchTerms}');
    else if (e.tagName === 'INPUT' && e.type === 'hidden') parts.push(encodeURIComponent(e.name) + '=' + encodeURIComponent(e.value));
  }
  return { t: a.origin + a.pathname + '?' + parts.join('&') };
} catch (e) { return null; } })()"#;

/// Texte sélectionné dans la page → (mots cherchés, extrait pour le menu). Espaces regroupés, 400 caractères au
/// plus cherchés, 32 montrés. Rien pour une sélection vide.
pub fn menu_query(sel: &str) -> Option<(String, String)> {
    let q: String = sel.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(400).collect();
    if q.is_empty() {
        return None;
    }
    let short: String = q.chars().take(32).collect();
    let short = if short.len() < q.len() { format!("{short}…") } else { short };
    Some((q, short))
}

/// Clic droit sur du texte sélectionné dans la page : « Rechercher « … » » en tête du menu de WebView2, avec le
/// moteur choisi, dans un nouvel onglet (privé si l'onglet l'est). Rien d'autre du menu n'est touché.
pub(crate) unsafe fn hook_menu(v: &wry::WebView, id: u32, proxy: &tao::event_loop::EventLoopProxy<crate::Ev>) {
    use webview2_com::{ContextMenuRequestedEventHandler, CustomItemSelectedEventHandler, Microsoft::Web::WebView2::Win32::*};
    use windows::core::{BOOL, HSTRING, Interface, PWSTR};
    use wry::WebViewExtWindows;
    unsafe {
        let core = v.webview();
        let (Ok(c11), Ok(c2)) = (core.cast::<ICoreWebView2_11>(), core.cast::<ICoreWebView2_2>()) else { return };
        let Ok(env) = c2.Environment().and_then(|e| e.cast::<ICoreWebView2Environment9>()) else { return };
        let p = proxy.clone();
        let mut tok = 0i64;
        let _ = c11.add_ContextMenuRequested(
            &ContextMenuRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let target = args.ContextMenuTarget()?;
                let mut has = BOOL(0);
                target.HasSelection(&mut has)?;
                if !has.as_bool() {
                    return Ok(());
                }
                let mut raw = PWSTR::null();
                target.SelectionText(&mut raw)?;
                let Some((q, short)) = menu_query(&webview2_com::take_pwstr(raw)) else { return Ok(()) };
                let label = crate::i18n::trf("Search for “{q}”", &[("q", &short)]);
                let item = env.CreateContextMenuItem(&HSTRING::from(label), None, COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND)?;
                let p2 = p.clone();
                let mut t2 = 0i64;
                item.add_CustomItemSelected(
                    &CustomItemSelectedEventHandler::create(Box::new(move |_, _| {
                        let q = q.clone();
                        let _ = p2.send_event(crate::Ev::Do(Box::new(move |app: &mut crate::App| {
                            if app.focus_tab(id) {
                                app.search_new_tab(id, &q);
                            }
                        })));
                        Ok(())
                    })),
                    &mut t2,
                )?;
                let items = args.MenuItems()?;
                items.InsertValueAtIndex(0, &item)?;
                if let Ok(sep) = env.CreateContextMenuItem(&HSTRING::new(), None, COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SEPARATOR) {
                    let _ = items.InsertValueAtIndex(1, &sep);
                }
                Ok(())
            })),
            &mut tok,
        );
    }
}

impl crate::App {
    /// Recherche demandée telle quelle (palette, « Rechercher ») : toujours le moteur choisi, même pour « node.js ».
    pub(crate) fn search_for(&mut self, q: &str) {
        let q = q.trim();
        if !q.is_empty() {
            let url = fill(&self.search_template(), q);
            self.go(&url);
        }
    }

    /// Recherche du texte sélectionné dans la page de l'onglet `from` : un nouvel onglet, privé si celui-là l'est.
    pub(crate) fn search_new_tab(&mut self, from: u32, q: &str) {
        let private = self.idx(from).is_some_and(|i| self.tabs[i].private) || self.private_win;
        let url = fill(&self.search_template(), q);
        self.new_tab(Some(url), true, private);
    }

    /// « Ajouter la recherche de ce site » : le modèle lu dans la page active est envoyé à l'interface
    /// (siteSearchFound), qui le vérifie et le propose dans Réglages › Général.
    pub(crate) fn site_search(&mut self) {
        let Some(t) = self.tabs.get(self.active) else { return };
        let url = t.url.clone();
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return;
        }
        let Some(view) = t.view.as_ref() else { return };
        let (p, id) = (self.proxy.clone(), t.id);
        let _ = view.evaluate_script_with_callback(SITE_SEARCH_JS, move |r| {
            let found: Value = serde_json::from_str(&r).unwrap_or(Value::Null);
            let url = url.clone();
            let _ = p.send_event(crate::Ev::Do(Box::new(move |app: &mut crate::App| {
                if app.focus_tab(id) {
                    app.js(&format!("siteSearchFound({},{})", found, Value::from(url)));
                }
            })));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn url(cfg: Value, q: &str) -> String {
        fill(&template(&cfg, true, "#0a84ff"), q)
    }

    #[test]
    fn old_engines_keep_their_addresses() {
        // les adresses de la 1.9.0 (préfixe + mots), à l'identique
        for (k, pre) in [
            ("google", "https://www.google.com/search?q="),
            ("bing", "https://www.bing.com/search?q="),
            ("ddg", "https://duckduckgo.com/?q="),
            ("brave", "https://search.brave.com/search?q="),
            ("ecosia", "https://www.ecosia.org/search?q="),
            ("qwant", "https://www.qwant.com/?q="),
        ] {
            assert_eq!(url(json!({ "search": k }), "a b"), format!("{pre}a+b"));
        }
        assert_eq!(url(json!({}), "x"), "https://www.google.com/search?q=x");
        assert_eq!(url(json!({ "search": "inconnu" }), "x"), "https://www.google.com/search?q=x");
    }

    #[test]
    fn new_engines() {
        assert_eq!(url(json!({ "search": "startpage" }), "chat noir"), "https://www.startpage.com/sp/search?query=chat+noir");
        assert_eq!(url(json!({ "search": "mojeek" }), "chat"), "https://www.mojeek.com/search?q=chat");
    }

    #[test]
    fn encoding_accents_plus_percent_emoji() {
        assert_eq!(encode("été à Noël", true), "%C3%A9t%C3%A9+%C3%A0+No%C3%ABl");
        assert_eq!(encode("c++ & c#", true), "c%2B%2B+%26+c%23");
        assert_eq!(encode("100% sûr", true), "100%25+s%C3%BBr");
        assert_eq!(encode("🦊", true), "%F0%9F%A6%8A");
        assert_eq!(encode("a=b?c/d", true), "a%3Db%3Fc%2Fd");
        assert_eq!(encode("%s", true), "%25s"); // un %s tapé reste du texte
        assert_eq!(encode("a b", false), "a%20b");
    }

    #[test]
    fn fill_places_the_words() {
        assert_eq!(fill("https://ex.test/s?q=%s&lang=fr", "a b"), "https://ex.test/s?q=a+b&lang=fr");
        assert_eq!(fill("https://ex.test/search/%s", "a b"), "https://ex.test/search/a%20b");
        assert_eq!(fill("https://ex.test/#q=%s", "a b"), "https://ex.test/#q=a%20b");
        // les mots qui contiennent %s ne sont pas remplacés une 2e fois
        assert_eq!(fill("https://ex.test/?q=%s", "%s %s"), "https://ex.test/?q=%25s+%25s");
    }

    #[test]
    fn custom_engine() {
        let c = json!({ "search": "custom", "searchName": "Test", "searchUrl": "http://127.0.0.1:9541/find?q=%s&x=1" });
        assert_eq!(url(c, "été +1"), "http://127.0.0.1:9541/find?q=%C3%A9t%C3%A9+%2B1&x=1");
        // invalide ou absent : Google
        assert_eq!(url(json!({ "search": "custom", "searchUrl": "javascript:alert(%s)" }), "x"), "https://www.google.com/search?q=x");
        assert_eq!(url(json!({ "search": "custom" }), "x"), "https://www.google.com/search?q=x");
    }

    #[test]
    fn custom_validation() {
        assert_eq!(check_custom("https://search.example/?q=%s"), Ok(()));
        assert_eq!(check_custom("  HTTP://Example.com/s/%s  "), Ok(()));
        assert_eq!(check_custom("http://127.0.0.1:9541/?q=%s"), Ok(()));
        assert_eq!(check_custom(""), Err(Bad::Empty));
        assert_eq!(check_custom("   "), Err(Bad::Empty));
        assert_eq!(check_custom(&format!("https://e.com/?q=%s&p={}", "a".repeat(MAX_LEN))), Err(Bad::Long));
        assert_eq!(check_custom("https://e.com/?q=%s &x"), Err(Bad::Space));
        assert_eq!(check_custom("https://e.com/?q=%s\n"), Ok(())); // retour à la ligne final retiré par trim
        assert_eq!(check_custom("https://e.com/?a=\u{7}%s"), Err(Bad::Space));
        for hostile in [
            "javascript:alert(%s)",
            "JavaScript://e.com/%0aalert(%s)",
            "data:text/html,%s",
            "file:///C:/%s",
            "plume://settings/%s",
            "chrome-extension://abc/%s",
            "ftp://e.com/%s",
            "vbscript:%s",
            "//e.com/?q=%s",
            "e.com/?q=%s",
        ] {
            assert_eq!(check_custom(hostile), Err(Bad::Scheme), "{hostile}");
        }
        assert_eq!(check_custom("https://e.com/?q="), Err(Bad::NoPlaceholder));
        assert_eq!(check_custom("https://e.com/?q=%S"), Err(Bad::NoPlaceholder));
        assert_eq!(check_custom("https://e.com/?q=%s&r=%s"), Err(Bad::Twice));
        assert_eq!(check_custom("https://user:pw@e.com/?q=%s"), Err(Bad::Credentials));
        assert_eq!(check_custom("https://user@e.com/?q=%s"), Err(Bad::Credentials));
        assert_eq!(check_custom("https://e.com\\@evil.test/?q=%s"), Err(Bad::Credentials));
        assert_eq!(check_custom("https://e.com/?q=%s&mail=a@b"), Ok(())); // @ après le nom du site : permis
        assert_eq!(check_custom("https://%s.e.com/"), Err(Bad::InHost));
        assert_eq!(check_custom("https://e.com:%s/"), Err(Bad::InHost));
        assert_eq!(check_custom("https:///?q=%s"), Err(Bad::InHost));
    }

    #[test]
    fn a_1_9_0_profile_opens_unchanged() {
        // plume.json d'une 1.9.0 (schéma 3) : son moteur est gardé, les deux nouvelles clés arrivent vides
        let mut c = json!({"mode": "full", "cfgV": 3, "mod": ["search"], "search": "qwant", "theme": "dark"});
        crate::settings::migrate(&mut c);
        assert_eq!((c["search"].as_str(), c["searchName"].as_str(), c["searchUrl"].as_str()), (Some("qwant"), Some(""), Some("")));
        assert_eq!(url(c, "x"), "https://www.qwant.com/?q=x");
        // nouveau profil : Google, tant que Sam ne change pas le défaut du registre
        let mut n = json!({"cfgV": crate::settings::SCHEMA});
        crate::settings::migrate(&mut n);
        assert_eq!(n["search"], "google");
    }

    #[test]
    fn menu_selection() {
        assert_eq!(menu_query("  \n\t "), None);
        assert_eq!(menu_query(" chat\n  noir "), Some(("chat noir".into(), "chat noir".into())));
        let long = "é".repeat(500);
        let (q, short) = menu_query(&long).unwrap();
        assert_eq!(q.chars().count(), 400);
        assert_eq!(short, format!("{}…", "é".repeat(32)));
    }

    #[test]
    fn plume_engine_uses_documented_parameters_only() {
        let d = plume_ddg(true, "#30D158");
        assert!(d.starts_with("https://duckduckgo.com/?q=%s&"));
        assert!(d.contains("kae=d") && d.contains("k7=1c1c1e") && d.contains("k9=30d158"));
        let l = plume_ddg(false, "pas une couleur");
        assert!(l.contains("k7=f2f2f7") && l.contains("k9=0a84ff"));
        for u in [&d, &l] {
            // la publicité (k1) et l'en-tête (ko, kr) restent ceux de DuckDuckGo
            assert!(!u.contains("k1=") && !u.contains("ko=") && !u.contains("kr="), "{u}");
            assert!(check_custom(u).is_ok());
            let keys: Vec<&str> = u.split(['?', '&']).skip(1).map(|p| p.split('=').next().unwrap()).collect();
            assert_eq!(keys, ["q", "kae", "k7", "k8", "k9", "kaa", "kj", "kx", "kt"]);
        }
        let c = json!({ "search": "plume" });
        assert_eq!(fill(&template(&c, false, "#ff9f0a"), "météo"), fill(&plume_ddg(false, "#ff9f0a"), "météo"));
        assert!(fill(&template(&c, false, "#ff9f0a"), "météo").starts_with("https://duckduckgo.com/?q=m%C3%A9t%C3%A9o&kae=-1"));
    }
}
