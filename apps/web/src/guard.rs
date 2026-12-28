//! Who may ask Plume for what: the rules that keep web pages out of the browser's own powers, in one place and
//! tested on their own (pure functions). The interface's channel, the schemes a page may make Plume open, the
//! saved-login matching, the store page test, the popup placement, the page config a page receives.
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// The interface's own document: `plume://ui/`, which WebView2 serves as `http://plume.ui/` (wry's custom protocol).
/// Only a message from that origin is a message from Plume's interface; the view never shows anything else.
pub fn is_ui_origin(uri: &str) -> bool {
    let Some(rest) = uri.strip_prefix("http://plume.ui") else { return false };
    rest.is_empty() || rest.starts_with('/') || rest.starts_with('?') || rest.starts_with('#')
}

/// Where an address to open comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Src {
    /// typed, or picked by the person in Plume's own interface (bookmark, history, menu)
    Typed,
    /// dragged and dropped by the person onto the interface
    Drop,
    /// asked by web content (a link or window.open in a popup window, the peek, an extension page)
    Page,
}

fn scheme_of(url: &str) -> String {
    url.split_once(':').map(|(s, _)| s.trim().to_ascii_lowercase()).unwrap_or_default()
}

/// May Plume open this address in a tab for this source? Web content only ever gets http and https; a file
/// only when the person typed or dropped it, and a network share (`file://server/…`, `\\server\…`) only when typed.
pub fn may_open(url: &str, src: Src) -> bool {
    let u = url.trim();
    if u.is_empty() {
        return false;
    }
    let s = scheme_of(u);
    match src {
        Src::Typed => true,
        Src::Page => (s == "http" || s == "https") && u.contains("://"),
        Src::Drop => match s.as_str() {
            "http" | "https" => u.contains("://"),
            // file:///C:/… (local) only: file://server/share sends the Windows sign-in to that server
            "file" => {
                let rest = &u[5..];
                let rest = rest.trim_start_matches(['/', '\\']);
                let slashes = u[5..].len() - rest.len();
                slashes >= 3 && rest.as_bytes().get(1) == Some(&b':')
            }
            _ => false,
        },
    }
}

/// scheme, host (lower case, without "www.", with a port that is not the scheme's default) of an http(s) address.
pub fn origin_parts(url: &str) -> Option<(String, String)> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let a = rest.split(['/', '?', '#', '\\']).next().unwrap_or("");
    let a = a.rsplit_once('@').map_or(a, |(_, h)| h).to_ascii_lowercase();
    let def = if scheme == "https" { ":443" } else { ":80" };
    let a = a.strip_suffix(def).unwrap_or(&a);
    let h = a.trim_start_matches("www.");
    (!h.is_empty()).then(|| (scheme, h.to_string()))
}

/// How a saved login relates to the page asking for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fit {
    /// same scheme, host and port: may be filled (after the person's action)
    Exact,
    /// another host of the same site (or saved on http, page on https): offered, the person picks, never filled by itself
    Offer,
    /// never shown on that page
    No,
}

/// Scheme of a saved login: "s" when Plume wrote it (1.7.1 and later); a login saved before has none and counts
/// as https (the safe side: it is never given to an http page).
pub fn login_scheme(item: &Value) -> &str {
    match item["s"].as_str() {
        Some("http") => "http",
        _ => "https",
    }
}

/// Hosts that give each of their customers a name of its own below theirs, sometimes with the name of a region between.
const SHARED: &[&str] = &[
    "github.io",
    "gitlab.io",
    "bitbucket.io",
    "codeberg.page",
    "pages.dev",
    "workers.dev",
    "r2.dev",
    "web.app",
    "firebaseapp.com",
    "appspot.com",
    "run.app",
    "googleusercontent.com",
    "netlify.app",
    "vercel.app",
    "now.sh",
    "onrender.com",
    "fly.dev",
    "herokuapp.com",
    "railway.app",
    "deno.dev",
    "deno.net",
    "surge.sh",
    "glitch.me",
    "replit.app",
    "replit.dev",
    "repl.co",
    "streamlit.app",
    "hf.space",
    "lovable.app",
    "azurewebsites.net",
    "azurestaticapps.net",
    "azurecontainerapps.io",
    "cloudapp.azure.com",
    "cloudapp.net",
    "cloudfront.net",
    "amazonaws.com",
    "myshopify.com",
    "wixsite.com",
    "wixstudio.com",
    "webflow.io",
    "framer.app",
    "framer.website",
    "weebly.com",
    "ghost.io",
    "blogspot.com",
    "wordpress.com",
    "altervista.org",
    "neocities.org",
    "synology.me",
    "myqnapcloud.com",
    "duckdns.org",
    "ddns.net",
    "hopto.org",
    "zapto.org",
    "ngrok.io",
    "ngrok.app",
    "ngrok.dev",
    "ngrok-free.app",
    "ngrok-free.dev",
    "trycloudflare.com",
];

/// The part of a host that says whose site it is: its registrable domain (`popups::site`), one label more below the
/// national names such as gouv.fr.
fn owner(h: &str) -> String {
    let site = crate::popups::site(h);
    let national = matches!(site.split_once('.'), Some(("asso" | "gouv" | "govt", land)) if land.len() == 2) || site.starts_with("blogspot.");
    let below = h.strip_suffix(site.as_str()).unwrap_or("").trim_end_matches('.');
    match below.rsplit('.').next() {
        Some(name) if national && !name.is_empty() => format!("{name}.{site}"),
        _ => site,
    }
}

/// Two hosts (port left aside) of one owner: where the logins of one are offered on the other.
pub fn same_owner(a: &str, b: &str) -> bool {
    let bare = |h: &str| {
        let h = match h.strip_prefix('[') {
            Some(v6) => v6.split(']').next().unwrap_or(""),
            None => h.split(':').next().unwrap_or(""),
        };
        h.trim_end_matches('.').to_ascii_lowercase()
    };
    let below = |h: &str, top: &str| h.strip_suffix(top).is_some_and(|r| r.ends_with('.'));
    let (a, b) = (bare(a), bare(b));
    if a == b {
        return true;
    }
    match SHARED.iter().find(|s| [&a, &b].into_iter().any(|h| h == *s || below(h, s))) {
        // a site there, and the names below its own
        Some(top) => (below(&a, top) && below(&b, &a)) || (below(&b, top) && below(&a, &b)),
        None => owner(&a) == owner(&b),
    }
}

/// Saved login (`o` = host[:port] without www., `s` = scheme) against the page's address.
pub fn login_fit(item: &Value, page_url: &str) -> Fit {
    let Some((ps, ph)) = origin_parts(page_url) else { return Fit::No };
    let o = item["o"].as_str().unwrap_or("").trim().to_ascii_lowercase();
    let o = o.trim_start_matches("www.");
    if o.is_empty() {
        return Fit::No;
    }
    let is = login_scheme(item);
    // a login saved on https never goes to an http page
    if is == "https" && ps == "http" {
        return Fit::No;
    }
    if o == ph {
        return if is == ps { Fit::Exact } else { Fit::Offer };
    }
    let bare = |h: &str| -> String {
        match h.strip_prefix('[') {
            Some(v6) => v6.split(']').next().unwrap_or("").to_string(),
            None => h.split(':').next().unwrap_or("").to_string(),
        }
    };
    let port = |h: &str| h.strip_prefix('[').map_or(h, |v| v.split_once(']').map_or("", |x| x.1)).split_once(':').map(|x| x.1.to_string());
    // same site (one owner) and same port: offered only
    if port(o) == port(&ph) && same_owner(o, &ph) && bare(o).parse::<std::net::IpAddr>().is_err() {
        return Fit::Offer;
    }
    Fit::No
}

/// The Chrome Web Store page of an extension: its id, only on the store's own host and path.
pub fn store_page_id(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let (auth, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = auth.to_ascii_lowercase();
    let path = path.split(['?', '#']).next().unwrap_or("");
    let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    let ok = match host.as_str() {
        "chromewebstore.google.com" => segs.first() == Some(&"detail"),
        "chrome.google.com" => segs.first() == Some(&"webstore") && segs.get(1) == Some(&"detail"),
        _ => false,
    };
    if !ok {
        return None;
    }
    segs.iter().skip(1).find(|s| s.len() == 32 && s.bytes().all(|b| (b'a'..=b'p').contains(&b))).map(|s| s.to_string())
}

/// A popup window asked by a page (x, y, w, h in physical pixels) kept whole on the work area that holds it (or the
/// nearest one): never off screen, never larger than the screen.
pub fn clamp_rect(x: i32, y: i32, w: i32, h: i32, work: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    let (l, t, r, b) = work;
    let w = w.clamp(1, (r - l).max(1));
    let h = h.clamp(1, (b - t).max(1));
    (x.clamp(l, r - w), y.clamp(t, b - h), w, h)
}

/// The reader settings a page may write: a text size and one of the reader's themes, nothing else.
pub fn reader_pref(v: &Value) -> Option<(u64, &'static str)> {
    let size = v["size"].as_u64().filter(|s| (12..=40).contains(s))?;
    let theme = match v["theme"].as_str()? {
        "light" => "light",
        "sepia" => "sepia",
        "dark" => "dark",
        "auto" => "auto",
        _ => return None,
    };
    Some((size, theme))
}

/// What `of` has for `host`: its own entry, else the one of the nearest domain above it.
pub fn nearest<K: AsRef<str>, T>(host: &str, of: impl IntoIterator<Item = (K, T)>) -> Option<T> {
    let fits = |d: &str| !d.is_empty() && host.strip_suffix(d).is_some_and(|r| r.is_empty() || r.ends_with('.'));
    of.into_iter().filter(|x| fits(x.0.as_ref())).max_by_key(|x| x.0.as_ref().len()).map(|x| x.1)
}

/// What a page is told about Plume's settings: only what concerns its own host (never the user's lists of sites).
/// `full` is the whole page configuration (cfg_script), `host` the page's host (location.host without "www.").
pub fn page_cfg_for(full: &Value, host: &str) -> Value {
    let host = host.trim_start_matches("www.").to_ascii_lowercase();
    let bare = host.split(':').next().unwrap_or("").to_string();
    let has = |k: &str, h: &str| full[k].as_array().is_some_and(|l| l.iter().any(|x| x == h));
    let ab = full["ab"] == true && !has("allow", &bare);
    let dark = if full["darkAll"] == true { !has("light", &bare) } else { has("dark", &bare) };
    let na = &full["noAuto"];
    let has_na = |h: &str| na.as_array().is_some_and(|l| l.iter().any(|x| x == h));
    let auto = has_na(&bare) || (has_na("*") && !has_na(&format!("-{bare}")));
    let css = nearest(&host, full["cc"].as_object().into_iter().flatten()).and_then(Value::as_str).unwrap_or_default();
    let ccjs = nearest(&host, full["ccjs"].as_array().into_iter().flatten().filter_map(|x| Some((x.as_str()?, ())))).is_some();
    json!({"v": 2, "ab": ab, "dark": dark, "auto": auto, "css": css, "ccjs": ccjs, "peekSite": has("peekSites", &bare),
        "tint": full["tint"], "pf": full["pf"], "pfd": full["pfd"], "pwo": full["pwo"], "form": full["form"], "call": full["call"],
        "peek": full["peek"], "gest": full["gest"], "navSide": full["navSide"]})
}

/// The same thing for the pages to come: the script every document starts with (page_cfg.js), which works out by itself what
/// concerns its own site.
pub fn page_cfg_code(full: &Value) -> String {
    // (a JSON text is a JavaScript text too)
    fn cases<'a>(l: impl Iterator<Item = &'a str>) -> String {
        l.map(|h| format!("case {}:", json!(h))).collect()
    }
    let list = |k: &str| cases(full[k].as_array().into_iter().flatten().filter_map(Value::as_str));
    let dark_all = full["darkAll"] == true;
    let na: Vec<&str> = full["noAuto"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let auto_all = na.contains(&"*");
    // on everywhere: the sites it is off for; else the sites it is on for
    let auto = cases(na.iter().filter_map(|h| if auto_all { h.strip_prefix('-').filter(|h| !na.contains(h)) } else { Some(*h) }));
    let css: String = full["cc"].as_object().into_iter().flatten().map(|(h, c)| format!("case {}:css={c};break;", json!(h))).collect();
    let rest: String = ["tint", "pf", "pfd", "pwo", "form", "call", "peek", "gest", "navSide"].iter().map(|k| format!("{k}:{},", full[k])).collect();
    let code = include_str!("page_cfg.js");
    let mut out = code[code.find("'use strict'").unwrap_or(0)..].to_string();
    for (mark, by) in [
        ("AB", (full["ab"] == true).to_string()),
        ("DARKALL", dark_all.to_string()),
        ("AUTOALL", auto_all.to_string()),
        ("ALLOW", list("allow")),
        ("DARK", list(if dark_all { "light" } else { "dark" })),
        ("AUTO", auto),
        ("PEEK", list("peekSites")),
        ("CCJS", list("ccjs")),
        ("REST", rest),
        ("CSS", css), // (last: a style is the person's own text)
    ] {
        out = out.replacen(&format!("/*{mark}*/"), &by, 1);
    }
    out
}

/// Answers Plume asked a page for (Markdown export, Read later, colour picker, privacy report): a page's own message
/// is accepted only once, shortly after Plume asked that tab.
#[derive(Default)]
pub struct Asks(Vec<(u32, &'static str, Instant)>);

impl Asks {
    pub fn ask(&mut self, tab: u32, what: &'static str) {
        self.0.retain(|a| a.2.elapsed() < Duration::from_secs(60) && !(a.0 == tab && a.1 == what));
        self.0.push((tab, what, Instant::now()));
    }

    /// The answer was asked for (within `within`): true once.
    pub fn take(&mut self, tab: u32, what: &str, within: Duration) -> bool {
        match self.0.iter().position(|a| a.0 == tab && a.1 == what) {
            Some(k) => self.0.remove(k).2.elapsed() < within,
            None => false,
        }
    }
}

/// At most `n` uses per `per` (per tab): a page that has the person's click still cannot open tabs in a loop.
#[derive(Default)]
pub struct Rate(Vec<(u32, Instant)>);

impl Rate {
    pub fn allow(&mut self, tab: u32, n: usize, per: Duration) -> bool {
        self.0.retain(|x| x.1.elapsed() < per);
        if self.0.iter().filter(|x| x.0 == tab).count() >= n {
            return false;
        }
        self.0.push((tab, Instant::now()));
        true
    }
}

/// Host permissions of an extension, from its manifest: "all" for every site, else the hosts (deduplicated).
pub fn ext_hosts(m: &Value) -> (bool, Vec<String>) {
    let mut pats: Vec<String> = vec![];
    let mut take = |v: &Value| {
        for x in v.as_array().into_iter().flatten().filter_map(|x| x.as_str()) {
            pats.push(x.to_string());
        }
    };
    // (optional host permissions are asked by the extension later, not granted at install)
    take(&m["host_permissions"]);
    take(&m["permissions"]);
    for cs in m["content_scripts"].as_array().into_iter().flatten() {
        take(&cs["matches"]);
    }
    let mut all = false;
    let mut hosts: Vec<String> = vec![];
    for p in pats {
        if p == "<all_urls>" {
            all = true;
            continue;
        }
        let Some((scheme, rest)) = p.split_once("://") else { continue }; // API permission (storage, tabs…)
        if !matches!(scheme, "*" | "http" | "https" | "ws" | "wss" | "ftp" | "file") {
            continue;
        }
        let h = rest.split('/').next().unwrap_or("");
        if h == "*" || h.is_empty() {
            all = true;
            continue;
        }
        let h = h.trim_start_matches("*.").to_string();
        if !hosts.contains(&h) {
            hosts.push(h);
        }
    }
    (all, hosts)
}

/// A download started in a private window (`"priv": true` in its entry) is listed only in private windows.
pub fn dl_shown(d: &Value, private_win: bool) -> bool {
    private_win || d["priv"] != true
}

/// "Clear" in a window empties only what that window lists: running downloads stay, and so does what a normal window
/// does not show (a private window's downloads).
pub fn dl_kept_on_clear(d: &Value, private_win: bool) -> bool {
    d["state"] == "run" || !dl_shown(d, private_win)
}

/// "Try again" on a failed download: its address opened again. Not for the video downloads (a tool made them, not a link).
pub fn dl_can_retry(d: &Value) -> bool {
    d["state"] == "fail" && d["media"] != true && may_open(d["url"].as_str().unwrap_or(""), Src::Page)
}

/// No private window left: a private window's finished downloads leave the list (a running one leaves it at its end).
pub fn dl_kept_without_private(d: &Value) -> bool {
    d["priv"] != true || d["state"] == "run"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_failed_link_download_is_tried_again() {
        use serde_json::json;
        assert!(dl_can_retry(&json!({"state": "fail", "url": "https://a.example/f.zip"})));
        for d in [
            json!({"state": "run", "url": "https://a.example/f.zip"}),
            json!({"state": "done", "url": "https://a.example/f.zip"}),
            json!({"state": "fail", "url": "https://a.example/v", "media": true}),
            json!({"state": "fail", "url": "blob:https://a.example/1"}),
            json!({"state": "fail", "url": "file:///C:/x"}),
            json!({"state": "fail"}),
        ] {
            assert!(!dl_can_retry(&d), "{d}");
        }
    }

    #[test]
    fn only_the_interface_origin_is_the_interface() {
        assert!(is_ui_origin("http://plume.ui/"));
        assert!(is_ui_origin("http://plume.ui"));
        assert!(is_ui_origin("http://plume.ui/?x#y"));
        for bad in [
            "http://plume.ui.evil.example/",
            "https://plume.ui/",
            "http://plume.uix/",
            "http://evil.example/plume.ui/",
            "http://plume.ui@evil.example/",
            "http://127.0.0.1:49001/evil",
            "about:blank",
            "data:text/html,x",
            "file://localhost/C:/x.html",
            "",
        ] {
            assert!(!is_ui_origin(bad), "{bad}");
        }
    }

    #[test]
    fn which_schemes_a_page_may_open() {
        // web content: http and https only
        assert!(may_open("https://example.com/", Src::Page) && may_open("http://example.com/x", Src::Page));
        for bad in [
            "file://attacker.example/share/x.html",
            "file:///C:/Windows/win.ini",
            "\\\\server\\share\\x",
            "javascript:alert(1)",
            "ms-settings:privacy",
            "data:text/html,x",
            "chrome-extension://abc/x.html",
            "plume://settings",
            "about:blank",
            "http:evil",
        ] {
            assert!(!may_open(bad, Src::Page), "{bad}");
        }
        // dropped by the person: a local file yes, a network share never
        assert!(may_open("file:///C:/Users/x/page.html", Src::Drop) && may_open("https://example.com/", Src::Drop));
        assert!(!may_open("file://attacker.example/share/x.html", Src::Drop));
        assert!(!may_open("file:////attacker.example/share/x.html", Src::Drop));
        assert!(!may_open("file://127.0.0.1/c$/x", Src::Drop));
        assert!(!may_open("javascript:alert(1)", Src::Drop));
        // typed: what the person typed
        assert!(may_open("file://server/share/x.html", Src::Typed) && may_open("plume://settings", Src::Typed));
    }

    #[test]
    fn sites_of_a_shared_host_have_different_owners() {
        let fit = |o: &str, page: &str| login_fit(&json!({"o": o, "s": "https"}), &format!("https://{page}/login"));
        for (a, b) in [
            ("alice.github.io", "evil.github.io"),
            ("one.myshopify.com", "two.myshopify.com"),
            ("a.pages.dev", "b.a2.pages.dev"),
            ("one.r.appspot.com", "two.r.appspot.com"),
            ("one.2.azurestaticapps.net", "two.2.azurestaticapps.net"),
            ("one.blogspot.co.uk", "two.blogspot.co.uk"),
            ("x.web.app", "y.web.app"),
            ("impots.gouv.fr", "ants.gouv.fr"),
            ("club.asso.fr", "other.asso.fr"),
            ("bucket.s3.amazonaws.com", "other.s3.amazonaws.com"),
            ("alice.github.io", "github.io"),
            ("one.co.uk", "two.co.uk"),
        ] {
            assert_eq!((fit(a, b), fit(b, a)), (Fit::No, Fit::No), "{a} {b}");
            assert_eq!((fit(a, a), fit(b, b)), (Fit::Exact, Fit::Exact));
        }
        // the hosts of one owner still share their logins, as a choice
        for (a, b) in [
            ("alice.github.io", "shop.alice.github.io"),
            ("impots.gouv.fr", "cfspart.impots.gouv.fr"),
            ("a.impots.gouv.fr", "b.impots.gouv.fr"),
            ("accounts.google.com", "mail.google.com"),
            ("shop.one.co.uk", "one.co.uk"),
            ("notgithub.io", "a.notgithub.io"),
        ] {
            assert_eq!((fit(a, b), fit(b, a)), (Fit::Offer, Fit::Offer), "{a} {b}");
        }
        assert!(same_owner("a.example.com:8443", "b.example.com") && !same_owner("10.0.0.1", "1.0.0.1") && same_owner("[::1]:80", "[::1]"));
    }

    #[test]
    fn saved_logins_fit_their_own_origin_only() {
        let https = json!({"o": "bank.com", "u": "a", "p": "x", "s": "https"});
        let legacy = json!({"o": "bank.com", "u": "a", "p": "x"});
        let http = json!({"o": "intranet.local:8080", "u": "a", "p": "x", "s": "http"});
        assert_eq!(login_fit(&https, "https://bank.com/login"), Fit::Exact);
        assert_eq!(login_fit(&https, "https://www.bank.com/login"), Fit::Exact);
        assert_eq!(login_fit(&legacy, "https://bank.com/"), Fit::Exact, "a login saved before keeps working on https");
        // never on http when saved on https (or saved before, scheme unknown)
        assert_eq!(login_fit(&https, "http://bank.com/login"), Fit::No);
        assert_eq!(login_fit(&legacy, "http://bank.com/login"), Fit::No);
        // other hosts of the same site: offered, never filled by themselves
        assert_eq!(login_fit(&https, "https://user-content.bank.com/"), Fit::Offer);
        assert_eq!(login_fit(&json!({"o": "login.bank.com", "s": "https"}), "https://bank.com/"), Fit::Offer);
        assert_eq!(login_fit(&json!({"o": "a.bank.com", "s": "https"}), "https://b.bank.com/"), Fit::Offer);
        // another site, or a look-alike
        assert_eq!(login_fit(&https, "https://notbank.com/"), Fit::No);
        assert_eq!(login_fit(&https, "https://bank.com.evil.example/"), Fit::No);
        // ports and schemes
        assert_eq!(login_fit(&http, "http://intranet.local:8080/"), Fit::Exact);
        assert_eq!(login_fit(&http, "http://intranet.local:9090/"), Fit::No);
        assert_eq!(login_fit(&http, "https://intranet.local:8080/"), Fit::Offer, "saved on http, page on https: offered");
        // localhost and its subdomains are separate local apps: nothing shared
        assert_eq!(login_fit(&json!({"o": "localhost:49002", "s": "http"}), "http://a.localhost:49002/"), Fit::No);
        assert_eq!(login_fit(&json!({"o": "127.0.0.1:49001", "s": "http"}), "http://127.0.0.1:49001/x"), Fit::Exact);
        assert_eq!(login_fit(&json!({"o": "10.0.0.1", "s": "https"}), "https://1.0.0.1/"), Fit::No);
        assert_eq!(login_fit(&https, "about:blank"), Fit::No);
        assert_eq!(login_fit(&https, "file:///C:/bank.com/x.html"), Fit::No);
        assert_eq!(login_fit(&json!({"o": ""}), "https://bank.com/"), Fit::No);
    }

    #[test]
    fn store_bar_only_on_the_store() {
        let id = "ddkjiahejlhfcafbddmgiahcphecmpfh";
        assert_eq!(store_page_id(&format!("https://chromewebstore.google.com/detail/ublock-origin-lite/{id}?hl=fr")).as_deref(), Some(id));
        assert_eq!(store_page_id(&format!("https://chromewebstore.google.com/detail/{id}")).as_deref(), Some(id));
        assert_eq!(store_page_id(&format!("https://chrome.google.com/webstore/detail/x/{id}")).as_deref(), Some(id));
        for bad in [
            format!("https://evil.example/chromewebstore.google.com/detail/x/{id}"),
            format!("https://chromewebstore.google.com.evil.example/detail/x/{id}"),
            format!("http://chromewebstore.google.com/detail/x/{id}"),
            format!("https://evil.example/?u=https://chromewebstore.google.com/detail/x/{id}"),
            format!("https://chromewebstore.google.com/search/{id}"),
            "https://chromewebstore.google.com/detail/x/notanid".to_string(),
        ] {
            assert_eq!(store_page_id(&bad), None, "{bad}");
        }
    }

    #[test]
    fn popups_stay_on_screen() {
        let work = (0, 0, 1920, 1040);
        assert_eq!(clamp_rect(-5000, -5000, 480, 640, work), (0, 0, 480, 640));
        assert_eq!(clamp_rect(5000, 5000, 480, 640, work), (1440, 400, 480, 640));
        assert_eq!(clamp_rect(100, 100, 4000, 4000, work), (0, 0, 1920, 1040));
        assert_eq!(clamp_rect(300, 200, 480, 640, work), (300, 200, 480, 640));
        // a second screen on the left
        assert_eq!(clamp_rect(-5000, 10, 480, 640, (-1920, 0, 0, 1080)), (-1920, 10, 480, 640));
    }

    #[test]
    fn reader_settings_from_a_page_are_checked() {
        assert_eq!(reader_pref(&json!({"size": 22, "theme": "sepia"})), Some((22, "sepia")));
        assert_eq!(reader_pref(&json!({"size": "<junk>", "theme": "dark"})), None);
        assert_eq!(reader_pref(&json!({"size": 20, "theme": {"x": 1}})), None);
        assert_eq!(reader_pref(&json!({"size": 9000, "theme": "dark"})), None);
    }

    #[test]
    fn a_page_gets_its_own_settings_only() {
        let full = json!({"ab": true, "allow": ["secret-allow.example", "news.example"], "dark": ["news.example"], "light": [], "darkAll": false,
            "cc": {"news.example": "body{x}", "bank.example": "secret"}, "ccjs": ["news.example", "secret-js.example"], "noAuto": ["*", "-news.example"],
            "peekSites": ["secret-peek.example"], "tint": true, "pf": "off", "peek": "shift"});
        let mine = page_cfg_for(&full, "www.news.example");
        assert_eq!(mine["ab"], false);
        assert_eq!(mine["dark"], true);
        assert_eq!(mine["css"], "body{x}");
        assert_eq!(mine["ccjs"], true);
        assert_eq!(mine["auto"], false);
        let other = page_cfg_for(&full, "shop.example:8443");
        assert_eq!(
            (other["ab"].clone(), other["dark"].clone(), other["css"].clone(), other["auto"].clone()),
            (json!(true), json!(false), json!(""), json!(true))
        );
        let text = format!("{mine}{other}");
        for secret in ["secret-allow.example", "bank.example", "secret-js.example", "secret-peek.example", "allow", "peekSites"] {
            assert!(!text.contains(secret), "{secret} leaked in {text}");
        }
        assert_eq!(page_cfg_for(&full, "m.news.example")["css"], "body{x}", "custom CSS of a site applies to its subdomains, as before");
    }

    #[test]
    fn the_nearest_domain_gives_its_customization() {
        let full = json!({"cc": {"example.com": "parent", "zoo.example.com": "zoo"}, "ccjs": []});
        let css = |h: &str| page_cfg_for(&full, h)["css"].clone();
        assert_eq!((css("zoo.example.com"), css("a.zoo.example.com")), (json!("zoo"), json!("zoo")));
        assert_eq!((css("blog.example.com"), css("www.example.com")), (json!("parent"), json!("parent")));
        assert_eq!((css("badexample.com"), css("com")), (json!(""), json!("")));
    }

    /// The script every document starts with (its logic: tests/page_cfg.test.js).
    #[test]
    fn the_page_script_is_filled() {
        let mut full = json!({"ab": true, "allow": ["a.example", "\"b"], "dark": ["d.example"], "light": ["l.example"], "darkAll": false,
            "cc": {"c.example": "body{/*REST*/}</script>"}, "ccjs": ["j.example"], "noAuto": ["*", "-n.example"], "peekSites": [], "tint": true, "pf": "off", "gest": null});
        let code = page_cfg_code(&full);
        assert!(code.starts_with("'use strict'"));
        for part in [
            "ab = true, dark = false, auto = true",
            "case \"a.example\":case \"\\\"b\": ab = false",
            "case \"d.example\": dark",
            "case \"n.example\": auto",
            "case \"c.example\":css=\"body{/*REST*/}</script>\";break; default",
            "case \"j.example\": ccjs",
            "peekSite, tint:true,pf:\"off\",",
            "gest:null,",
        ] {
            assert!(code.contains(part), "{part} in {code}");
        }
        full["darkAll"] = json!(true);
        full["noAuto"] = json!(["n.example"]);
        let code = page_cfg_code(&full);
        assert!(code.contains("dark = true, auto = false") && code.contains("case \"l.example\": dark") && code.contains("case \"n.example\": auto"));
    }

    #[test]
    fn asked_answers_are_taken_once() {
        let mut a = Asks::default();
        assert!(!a.take(1, "md", Duration::from_secs(30)), "never asked");
        a.ask(1, "md");
        assert!(!a.take(2, "md", Duration::from_secs(30)), "another tab");
        assert!(!a.take(1, "rl", Duration::from_secs(30)), "another answer");
        assert!(a.take(1, "md", Duration::from_secs(30)));
        assert!(!a.take(1, "md", Duration::from_secs(30)), "only once");
        let mut r = Rate::default();
        assert!((0..3).all(|_| r.allow(7, 3, Duration::from_secs(10))));
        assert!(!r.allow(7, 3, Duration::from_secs(10)) && r.allow(8, 3, Duration::from_secs(10)));
    }

    #[test]
    fn extension_host_permissions() {
        let (all, h) = ext_hosts(&json!({"permissions": ["storage", "tabs"], "host_permissions": ["<all_urls>"]}));
        assert!(all && h.is_empty());
        let (all, h) = ext_hosts(
            &json!({"permissions": ["storage", "https://*.github.com/*"], "content_scripts": [{"matches": ["https://example.com/*", "https://github.com/*"]}]}),
        );
        assert!(!all);
        assert_eq!(h, vec!["github.com".to_string(), "example.com".to_string()]);
        let (all, _) = ext_hosts(&json!({"content_scripts": [{"matches": ["*://*/*"]}]}));
        assert!(all);
        let (all, h) = ext_hosts(&json!({"permissions": ["storage"]}));
        assert!(!all && h.is_empty());
    }

    /// A file downloaded in a private window never shows in a normal window's Downloads panel, "Clear" in a normal
    /// window does not empty a private window's list, and once no private window is left its finished downloads go.
    #[test]
    fn private_downloads_stay_in_private_windows() {
        let list = [
            json!({"id": 1, "name": "normal.txt", "state": "done"}),
            json!({"id": 2, "name": "private-done.txt", "state": "done", "priv": true}),
            json!({"id": 3, "name": "private-run.txt", "state": "run", "priv": true}),
            json!({"id": 4, "name": "normal-run.txt", "state": "run"}),
        ];
        let names = |keep: &dyn Fn(&Value) -> bool| list.iter().filter(|d| keep(d)).map(|d| d["id"].as_u64().unwrap()).collect::<Vec<_>>();
        // listed
        assert_eq!(names(&|d| dl_shown(d, false)), [1, 4], "a normal window lists only normal downloads");
        assert_eq!(names(&|d| dl_shown(d, true)), [1, 2, 3, 4], "a private window lists everything");
        // "Clear"
        assert_eq!(names(&|d| dl_kept_on_clear(d, false)), [2, 3, 4], "clear in a normal window keeps the private list");
        assert_eq!(names(&|d| dl_kept_on_clear(d, true)), [3, 4], "clear in a private window keeps what runs");
        // the last private window is closed
        assert_eq!(names(&dl_kept_without_private), [1, 3, 4], "finished private downloads leave, running ones stay");
        // an entry with no mark (every download before this change, and a normal one) is a normal download
        assert!(dl_shown(&json!({"id": 5, "state": "done", "priv": false}), false));
    }
}
