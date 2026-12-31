//! Right click: the menu of WebView2 with what Plume adds to it.
//! - A field of the interface (address bar, settings, master password…): cut, copy, paste, select all; in the address bar
//!   also "Paste and go". Everywhere else the interface shows its own menus (app.js), WebView2 none.
//! - An address that carries tracking codes, as a link of a page or selected in a field: "Copy clean link".
use crate::{App, Ev, clip, i18n};
use std::sync::atomic::{AtomicU32, Ordering};
use tao::{event_loop::EventLoopProxy, platform::windows::WindowExtWindows};
use webview2_com::{ContextMenuRequestedEventHandler, CustomItemSelectedEventHandler, Microsoft::Web::WebView2::Win32::*};
use windows::{
    Win32::Foundation::HWND,
    core::{BOOL, HSTRING, Interface, PWSTR, Result},
};
use wry::WebViewExtWindows;

/// The window whose address bar has the keyboard (0: none), as its interface says.
pub static BAR: AtomicU32 = AtomicU32::new(0);

/* ---------- Tracking codes ---------- */

/// Parameters that only say where a click comes from, whatever the site.
const CODES: &[&str] = &[
    "fbclid",
    "gclid",
    "gclsrc",
    "gbraid",
    "wbraid",
    "dclid",
    "msclkid",
    "yclid",
    "ysclid",
    "twclid",
    "ttclid",
    "li_fat_id",
    "igshid",
    "mc_cid",
    "mc_eid",
    "mkt_tok",
    "oly_anon_id",
    "oly_enc_id",
    "vero_id",
    "_hsenc",
    "_hsmi",
    "__hstc",
    "__hssc",
    "__hsfp",
    "_openstat",
    "s_cid",
    "wickedid",
    "rb_clickid",
];

/// The same on some sites only: elsewhere these short names may matter.
const ON_SITES: &[(&[&str], &[&str])] = &[
    (&["youtube.com", "youtu.be"], &["si", "feature", "pp"]),
    (&["spotify.com"], &["si", "context", "nd"]),
    (&["instagram.com", "threads.net", "threads.com"], &["igsh", "xmt"]),
    (&["twitter.com", "x.com"], &["s", "t", "ref_src", "ref_url"]),
    (&["facebook.com"], &["mibextid", "rdid", "share_url"]),
    (&["tiktok.com"], &["_t", "_r", "is_from_webapp", "sender_device"]),
];

/// The address without its tracking codes; None: it has none (or is not one of a site). The rest stays as it is, to the letter.
pub fn clean(url: &str) -> Option<String> {
    let url = url.trim();
    let after = url.get(..8).filter(|s| s.eq_ignore_ascii_case("https://")).or_else(|| url.get(..7).filter(|s| s.eq_ignore_ascii_case("http://")))?.len();
    if url.contains(char::is_whitespace) {
        return None;
    }
    let (page, end) = url.split_at(url.find('#').unwrap_or(url.len()));
    let (base, query) = page.split_once('?')?;
    let host = base[after..].split('/').next().unwrap_or("").to_ascii_lowercase();
    let host = host.rsplit('@').next().unwrap_or("").split(':').next().unwrap_or("");
    let here = |d: &&str| host.strip_suffix(*d).is_some_and(|r| r.is_empty() || r.ends_with('.'));
    let code = |part: &str| {
        let name = part.split('=').next().unwrap_or("").to_ascii_lowercase();
        name.starts_with("utm_")
            || CODES.contains(&name.as_str())
            || ON_SITES.iter().any(|(sites, names)| names.contains(&name.as_str()) && sites.iter().any(here))
    };
    let kept: Vec<&str> = query.split('&').filter(|p| !code(p)).collect();
    if kept.len() == query.split('&').count() {
        return None;
    }
    let kept = kept.join("&");
    Some(if kept.is_empty() { format!("{base}{end}") } else { format!("{base}?{kept}{end}") })
}

/* ---------- The menus ---------- */

type Env = ICoreWebView2Environment9;
type Items = ICoreWebView2ContextMenuItemCollection;

pub fn environment(core: &ICoreWebView2) -> Result<Env> {
    unsafe { core.cast::<ICoreWebView2_2>()?.Environment()?.cast() }
}

/// A line of ours at the place `at`; `run` is called in Plume's loop when it is chosen.
pub fn insert(env: &Env, items: &Items, at: u32, label: &str, proxy: &EventLoopProxy<Ev>, run: impl Fn(&mut App) + Clone + Send + 'static) -> Result<()> {
    unsafe {
        let item = env.CreateContextMenuItem(&HSTRING::from(label), None, COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND)?;
        let (p, mut tok) = (proxy.clone(), 0i64);
        item.add_CustomItemSelected(
            &CustomItemSelectedEventHandler::create(Box::new(move |_, _| {
                let run = run.clone();
                let _ = p.send_event(Ev::Do(Box::new(move |app: &mut App| run(app))));
                Ok(())
            })),
            &mut tok,
        )?;
        items.InsertValueAtIndex(at, &item)
    }
}

pub fn separator(env: &Env, items: &Items, at: u32) {
    unsafe {
        if let Ok(s) = env.CreateContextMenuItem(&HSTRING::new(), None, COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SEPARATOR) {
            let _ = items.InsertValueAtIndex(at, &s);
        }
    }
}

/// (name, is it a line between two groups) of each line of the menu.
fn names(items: &Items) -> Result<Vec<(String, bool)>> {
    let mut n = 0u32;
    unsafe {
        items.Count(&mut n)?;
        (0..n)
            .map(|k| {
                let item = items.GetValueAtIndex(k)?;
                let (mut name, mut kind) = (PWSTR::null(), COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND::default());
                item.Name(&mut name)?;
                item.Kind(&mut kind)?;
                Ok((webview2_com::take_pwstr(name), kind == COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SEPARATOR))
            })
            .collect()
    }
}

fn copy_clean(url: String) -> impl Fn(&mut App) + Clone + Send + 'static {
    move |app| {
        let _ = app.copy(clip::TEXT, clip::wide(&url), false);
    }
}

/// "Copy clean link", under the "Copy link" of a page, when the link has something to lose.
pub fn on_link(env: &Env, target: &ICoreWebView2ContextMenuTarget, items: &Items, proxy: &EventLoopProxy<Ev>) -> Result<()> {
    let (mut has, mut u) = (BOOL(0), PWSTR::null());
    unsafe {
        target.HasLinkUri(&mut has)?;
        if !has.as_bool() {
            return Ok(());
        }
        target.LinkUri(&mut u)?;
    }
    let Some(url) = clean(&webview2_com::take_pwstr(u)) else { return Ok(()) };
    let l = names(items)?;
    let at = l.iter().position(|x| x.0 == "copyLinkLocation").map_or(l.len(), |k| k + 1);
    insert(env, items, at as u32, i18n::tr("Copy clean link"), proxy, copy_clean(url))
}

/// What stays of WebView2's menu in a field of the interface (the rest is about web pages).
const FIELD: &[&str] = &["undo", "redo", "cut", "copy", "paste", "selectAll"];

/// The places to take out, the last one first: what is not in `FIELD`, and the lines that then separate nothing.
fn superfluous(l: &[(String, bool)]) -> Vec<u32> {
    let mut out = vec![];
    // (a line stays only between two groups: it waits for the group that follows)
    let (mut group, mut line) = (false, None);
    for (k, (name, sep)) in l.iter().enumerate() {
        if *sep {
            if group && line.is_none() {
                line = Some(k as u32);
            } else {
                out.push(k as u32);
            }
        } else if FIELD.contains(&name.as_str()) {
            (group, line) = (true, None);
        } else {
            out.push(k as u32);
        }
    }
    out.extend(line);
    out.sort_unstable();
    out.reverse();
    out
}

/// The interface of the window `wid`: a menu in its fields, none elsewhere.
pub fn hook_fields(v: &wry::WebView, wid: u32, proxy: &EventLoopProxy<Ev>) {
    let core = v.webview();
    let (Ok(c11), Ok(env)) = (core.cast::<ICoreWebView2_11>(), environment(&core)) else { return };
    let (p, mut tok) = (proxy.clone(), 0i64);
    unsafe {
        let _ = c11.add_ContextMenuRequested(
            &ContextMenuRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let target = args.ContextMenuTarget()?;
                let mut edit = BOOL(0);
                target.IsEditable(&mut edit)?;
                if !edit.as_bool() {
                    return args.SetHandled(true);
                }
                let items = args.MenuItems()?;
                let l = names(&items)?;
                // (names WebView2 would have changed: its menu stays whole)
                if l.iter().any(|x| x.0 == "paste") {
                    for k in superfluous(&l) {
                        items.RemoveValueAtIndex(k)?;
                    }
                }
                let l = names(&items)?;
                let place = |n: &str| l.iter().position(|x| x.0 == n).map(|k| k as u32 + 1);
                if BAR.load(Ordering::Relaxed) == wid
                    && let Some(at) = place("paste")
                    && clip::has_text()
                {
                    insert(&env, &items, at, i18n::tr("Paste and go"), &p, move |app| app.paste_and_go(wid))?;
                }
                // (nothing selected: WebView2 refuses to tell the text)
                let mut sel = PWSTR::null();
                let _ = target.SelectionText(&mut sel);
                if let Some(url) = clean(&webview2_com::take_pwstr(sel))
                    && let Some(at) = place("copy")
                {
                    insert(&env, &items, at, i18n::tr("Copy clean link"), &p, copy_clean(url))?;
                }
                test_menu(&args, &items)
            })),
            &mut tok,
        );
    }
}

/// Test builds: the lines of the menu are written in the file `PLUME_TEST_MENU`, and the one that `<file>.pick` names is
/// chosen; no menu shows.
#[cfg(feature = "test-hook")]
pub fn test_menu(args: &ICoreWebView2ContextMenuRequestedEventArgs, items: &Items) -> Result<()> {
    use std::io::Write;
    let Some(f) = std::env::var_os("PLUME_TEST_MENU") else { return Ok(()) };
    let pick = std::fs::read_to_string(std::path::Path::new(&f).with_extension("pick")).unwrap_or_default();
    let mut out = vec![];
    for (k, (name, sep)) in names(items)?.into_iter().enumerate() {
        let (mut label, mut on, mut id) = (PWSTR::null(), BOOL(0), 0i32);
        unsafe {
            // (some lines, such as Undo when there is nothing to undo, refuse one of these questions)
            let item = items.GetValueAtIndex(k as u32)?;
            let _ = (item.Label(&mut label), item.IsEnabled(&mut on), item.CommandId(&mut id));
        }
        let label = webview2_com::take_pwstr(label);
        if !pick.is_empty() && (label == pick || name == pick) {
            unsafe { args.SetSelectedCommandId(id)? };
        }
        out.push(serde_json::json!([if sep { "-" } else { name.as_str() }, label, on.as_bool()]));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(f) {
        let _ = writeln!(f, "{}", serde_json::Value::Array(out));
    }
    unsafe { args.SetHandled(true) }
}
#[cfg(not(feature = "test-hook"))]
pub fn test_menu(_: &ICoreWebView2ContextMenuRequestedEventArgs, _: &Items) -> Result<()> {
    Ok(())
}

/// A copied text as one line of the address bar: an address cut by the end of a line is whole again.
fn one_line(text: &str) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let joined = lines.concat();
    let cut = lines.len() > 1 && !joined.contains(char::is_whitespace) && joined.contains("://") && joined.matches("://").count() == 1;
    let s = if cut { joined } else { lines.join(" ") };
    s.chars().filter(|c| !c.is_control()).collect()
}

impl App {
    fn paste_and_go(&mut self, wid: u32) {
        if !self.focus_win(wid) {
            return;
        }
        let text = one_line(&clip::text(Some(HWND(self.window.hwnd() as _))).unwrap_or_default());
        if !text.is_empty() {
            self.js(&format!("go({})", serde_json::json!(text))); // (as if it had been typed: the pages of Plume, a site chosen with Tab)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clean_link_loses_its_codes_and_nothing_else() {
        for (u, want) in [
            ("https://a.example/p?utm_source=x&id=7&UTM_Medium=y#part", "https://a.example/p?id=7#part"),
            ("https://a.example/?fbclid=abc", "https://a.example/"),
            ("http://a.example/p?a=1&gclid=z&b=%20+c", "http://a.example/p?a=1&b=%20+c"),
            ("https://youtu.be/xyz?si=abc&t=42", "https://youtu.be/xyz?t=42"),
            ("https://www.youtube.com/watch?v=xyz&feature=shared", "https://www.youtube.com/watch?v=xyz"),
            ("https://open.spotify.com/track/1?si=2", "https://open.spotify.com/track/1"),
            ("https://x.com/a/status/1?s=20&t=abc", "https://x.com/a/status/1"),
            // what follows # is the page's
            ("https://a.example/?utm_id=1#/x?utm_source=y", "https://a.example/#/x?utm_source=y"),
        ] {
            assert_eq!(clean(u).as_deref(), Some(want), "{u}");
        }
        for u in [
            "https://a.example/p?id=7",
            "https://a.example/",
            // short names that mean something elsewhere, sites that only look like the others
            "https://shop.example/?s=shoes&t=1&si=2&feature=x",
            "https://notyoutube.com/?si=1",
            "https://youtube.com.example/?si=1",
            "https://a.example/#?utm_source=x",
            "https://a.example/?redirect=utm_source",
            "file:///C:/a.html?utm_source=x",
            "two words https://a.example/?utm_source=x",
            "",
            "é",
        ] {
            assert_eq!(clean(u), None, "{u}");
        }
    }

    #[test]
    fn the_menu_of_a_field_keeps_what_edits_a_text() {
        let l = |s: &str| s.split(' ').map(|n| (n.trim_start_matches('-').to_string(), n.starts_with('-'))).collect::<Vec<_>>();
        let left = |s: &str| {
            let mut m = l(s);
            for k in superfluous(&m.clone()) {
                m.remove(k as usize);
            }
            m.iter().map(|x| if x.1 { "-" } else { &x.0 }).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(
            left("emoji - undo redo - cut copy paste pasteAndMatchStyle selectAll - webCapture share - inspectElement"),
            "undo redo - cut copy paste selectAll"
        );
        assert_eq!(left("- cut - emoji - selectAll -"), "cut - selectAll");
        assert_eq!(left("emoji - share"), "");
    }

    #[test]
    fn a_copied_text_becomes_one_line() {
        assert_eq!(one_line("  https://a.example/long-\r\npath?x=1\r\n"), "https://a.example/long-path?x=1");
        assert_eq!(one_line("two\r\n\r\n words\t"), "two words");
        assert_eq!(one_line("https://a.example/\nhttps://b.example/"), "https://a.example/ https://b.example/");
        assert_eq!(one_line(" \n"), "");
    }
}
