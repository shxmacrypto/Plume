//! A public playlist page read the way a visitor who is not signed in sees it: Windows' own browser engine
//! (WebView2) shows the page in a window that is never shown, and the songs are read from the list the page draws,
//! scrolled step by step (the list only draws the rows near the view and loads more as it scrolls).
//!
//! Nothing of the page's own is taken: no token, no call to the service's API, no sign-in, no click on "play", no
//! answer to what asks for an account. Its own profile folder (InPrivate, deleted after), sound off, closed at the
//! end or after a time limit. Without WebView2 on the PC (or its loader next to the app), None: the import keeps
//! what the plain pages gave.
//!
//! The list is recognised by its roles, not by class names made by a build tool: a `grid` whose rows carry
//! `aria-rowindex`, a song's link `/track/<id>`, artists' `/artist/`, album's `/album/`, a length "3:45".

use std::{
    collections::BTreeMap,
    ffi::c_void,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use webview2_com::{
    CoreWebView2EnvironmentOptions, CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler, DownloadStartingEventHandler,
    ExecuteScriptCompletedHandler, Microsoft::Web::WebView2::Win32::*, NavigationStartingEventHandler, NewWindowRequestedEventHandler,
    PermissionRequestedEventHandler,
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
            LibraryLoader::{GetModuleHandleW, GetProcAddress, LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW},
        },
        UI::WindowsAndMessaging::*,
    },
    core::{HRESULT, HSTRING, Interface, PCWSTR, PWSTR, w},
};

/// A row of the page's list.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// Its place in the list, from 1.
    pub pos: usize,
    pub title: String,
    pub artists: String,
    pub album: String,
    /// Seconds (0: not shown).
    pub dur: f64,
    /// The song's own id at the service (its link).
    pub id: Option<String>,
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// The rows read (in order of their place); `ended`: the list said all it had (else: stopped by time, by a
    /// list that stopped growing, or by the person).
    Rows { rows: Vec<Row>, ended: bool },
    /// No browser engine on this PC (or no loader): nothing was tried.
    NoEngine,
    /// The page came but no list could be recognised on it (a wall, or the page changed).
    NoList,
    /// The person stopped the import.
    Stopped,
}

/// What the page script returns (see READ).
#[derive(serde::Deserialize, Debug)]
struct Seen {
    grid: bool,
    #[serde(default)]
    rows: Vec<SeenRow>,
    #[serde(default)]
    end: bool,
}

#[derive(serde::Deserialize, Debug)]
struct SeenRow {
    p: usize,
    #[serde(default)]
    t: String,
    #[serde(default)]
    a: String,
    #[serde(default)]
    al: String,
    #[serde(default)]
    d: String,
    #[serde(default)]
    id: Option<String>,
}

/// Reads what the list shows now. The list: of the page's grids (a side bar can have its own), the one that says it
/// has the most rows. Rows: place (row index less the header row), title (the song link's text), artists, album,
/// length (the last "m:ss" of the row), song id (from the link). `end`: the list's last row is drawn, or its
/// scrolling box is at the bottom.
const READ: &str = concat!(
    r#"(() => {"#,
    include_str!("webpage_grid.js"),
    r#"
  const g = theGrid();
  if (!g) return JSON.stringify({grid: false});
  const head = g.querySelector('[role="row"] [role="columnheader"]') ? 1 : 0;
  const count = parseInt(g.getAttribute('aria-rowcount'), 10) || 0;
  const rows = []; let last = 0;
  for (const r of g.querySelectorAll('[role="row"][aria-rowindex]')) {
    if (r.querySelector('[role="columnheader"]')) continue;
    const i = parseInt(r.getAttribute('aria-rowindex'), 10);
    if (!(i > 0)) continue;
    last = Math.max(last, i);
    const link = r.querySelector('a[href*="/track/"]');
    const m = link ? (link.getAttribute('href') || '').match(/track\/([A-Za-z0-9]{22})/) : null;
    const artists = [...new Set([...r.querySelectorAll('a[href*="/artist/"]')].map(a => a.textContent.trim()).filter(Boolean))];
    const album = r.querySelector('a[href*="/album/"]');
    let d = '';
    const cells = [...r.querySelectorAll('[role="gridcell"]')].reverse();
    for (const c of cells) { const x = (c.textContent || '').trim().match(/(\d{1,2}:\d{2}(:\d{2})?)$/); if (x) { d = x[1]; break; } }
    rows.push({p: i - head, t: link ? link.textContent.trim() : '', a: artists.join(', '), al: album ? album.textContent.trim() : '', d, id: m ? m[1] : null});
  }
  const s = scroller(g);
  const bottom = s ? s.scrollTop + s.clientHeight >= s.scrollHeight - 4 : false;
  return JSON.stringify({grid: true, rows, end: (count > 0 && last >= count) || bottom});
})()"#
);

/// One step down the list: its last drawn row brought to the top of the view (whatever box scrolls it).
const SCROLL: &str = concat!(
    r#"(() => {"#,
    include_str!("webpage_grid.js"),
    r#"
  const g = theGrid();
  if (!g) return 0;
  const rows = [...g.querySelectorAll('[role="row"][aria-rowindex]')];
  if (!rows.length) return 0;
  rows.sort((a, b) => (+a.getAttribute('aria-rowindex')) - (+b.getAttribute('aria-rowindex')));
  rows[rows.length - 1].scrollIntoView({block: 'start'});
  return 1;
})()"#
);

/// Test builds: what the page looks like around its list, written to PLUME_MUSIC_PAGE_DEBUG at each step (the list's
/// row indexes, the boxes around it and how they scroll), to see how a real page is built.
#[cfg(feature = "test-hook")]
const PROBE: &str = concat!(
    r#"(() => {"#,
    include_str!("webpage_grid.js"),
    r#"
  const g = theGrid();
  const out = {vis: document.visibilityState, inner: [innerWidth, innerHeight], grids: document.querySelectorAll('[role="grid"],[role="treegrid"]').length};
  if (g) {
    out.rc = g.getAttribute('aria-rowcount'); out.rows = g.querySelectorAll('[role="row"]').length;
    const idx = [...g.querySelectorAll('[role="row"][aria-rowindex]')].map(r => +r.getAttribute('aria-rowindex')); out.idx = [Math.min(...idx), Math.max(...idx)];
    out.anc = []; let e = g;
    while (e) { const cs = getComputedStyle(e); out.anc.push([e.tagName, e.getAttribute('data-testid') || '', e.getAttribute('data-overlayscrollbars-viewport') || '', e.scrollHeight, e.clientHeight, e.scrollTop, cs.overflowY].join(' ')); e = e.parentElement; }
  }
  const d = document.scrollingElement; out.doc = [d.scrollHeight, d.clientHeight, d.scrollTop];
  return JSON.stringify(out);
})()"#
);

/// Where the WebView2 loader is: next to the app (the installer puts it there for Plume Web); a test build may say.
fn loader_path() -> Option<PathBuf> {
    #[cfg(any(test, feature = "test-hook"))]
    if let Some(p) = std::env::var_os("PLUME_MUSIC_WEBVIEW2_LOADER") {
        return Some(PathBuf::from(p)).filter(|p| p.is_file());
    }
    let p = std::env::current_exe().ok()?.parent()?.join("WebView2Loader.dll");
    p.is_file().then_some(p)
}

type CreateEnv = unsafe extern "system" fn(PCWSTR, PCWSTR, *mut c_void, *mut c_void) -> HRESULT;

/// Pumps this thread's messages until `rx` has an answer, `stop` is set or `until` passes.
fn pump<T>(rx: &mpsc::Receiver<T>, until: Instant, stop: &AtomicBool) -> Option<T> {
    loop {
        if let Ok(v) = rx.try_recv() {
            return Some(v);
        }
        if Instant::now() >= until || stop.load(Ordering::SeqCst) {
            return None;
        }
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let _ = MsgWaitForMultipleObjects(None, false, 15, QS_ALLINPUT);
        }
    }
}

/// Waits `d` while the messages go on (the page keeps working).
fn calm(d: Duration, stop: &AtomicBool) {
    let (_tx, rx) = mpsc::channel::<()>();
    let _ = pump(&rx, Instant::now() + d, stop);
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}

/// The hidden window that holds the page: never shown, never activated, not in the taskbar.
fn hidden_window() -> Option<HWND> {
    unsafe {
        let inst = GetModuleHandleW(None).ok()?;
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst.into(), lpszClassName: w!("PlumeMusicPageReader"), ..Default::default() };
        let _ = RegisterClassW(&wc);
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("PlumeMusicPageReader"),
            w!(""),
            WS_POPUP,
            -32000,
            -32000,
            1280,
            1800,
            None,
            None,
            Some(inst.into()),
            None,
        )
        .ok()
    }
}

/// Reads the list of the public page at `url` until it has `want` songs (or the list ends, stops growing, the
/// person stops, or `limit` passes). `progress(read)` after each step. `profile`: a folder of its own, emptied after.
pub fn read_list(url: &str, want: usize, limit: Duration, profile: &Path, stop: &AtomicBool, progress: &mut dyn FnMut(usize)) -> Outcome {
    let Some(loader) = loader_path() else { return Outcome::NoEngine };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let out = read_in(&loader, url, want, limit, profile, stop, progress);
    unsafe {
        CoUninitialize();
    }
    // the browser's processes leave after the page is closed: then its folder goes
    let end = Instant::now() + Duration::from_secs(15);
    while profile.exists() && std::fs::remove_dir_all(profile).is_err() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(250));
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn read_in(loader: &Path, url: &str, want: usize, limit: Duration, profile: &Path, stop: &AtomicBool, progress: &mut dyn FnMut(usize)) -> Outcome {
    let until = Instant::now() + limit;
    let create: CreateEnv = unsafe {
        let Ok(lib) = LoadLibraryExW(&HSTRING::from(loader), None, LOAD_WITH_ALTERED_SEARCH_PATH) else { return Outcome::NoEngine };
        let Some(f) = GetProcAddress(lib, windows::core::s!("CreateCoreWebView2EnvironmentWithOptions")) else { return Outcome::NoEngine };
        std::mem::transmute::<unsafe extern "system" fn() -> isize, CreateEnv>(f)
    };
    let _ = std::fs::create_dir_all(profile);
    // the environment: its own folder, no sound, the page kept awake although nobody sees it
    let options = CoreWebView2EnvironmentOptions::default();
    unsafe {
        options.set_additional_browser_arguments(
            "--mute-audio --disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows \
             --disable-features=CalculateNativeWinOcclusion --no-first-run"
                .into(),
        );
    }
    let options: ICoreWebView2EnvironmentOptions = options.into();
    let (tx, rx) = mpsc::channel();
    let handler: ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |r, env| {
        let _ = tx.send(r.ok().and(env));
        Ok(())
    }));
    let folder = HSTRING::from(profile);
    let hr = unsafe { create(PCWSTR::null(), PCWSTR(folder.as_ptr()), options.as_raw(), handler.as_raw()) };
    if hr.is_err() {
        return Outcome::NoEngine;
    }
    let Some(Some(env)) = pump(&rx, until, stop) else { return if stop.load(Ordering::SeqCst) { Outcome::Stopped } else { Outcome::NoEngine } };
    let Some(hwnd) = hidden_window() else { return Outcome::NoEngine };
    let out = with_window(&env, hwnd, url, want, until, stop, progress);
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
    drop(env);
    // a few messages so that the browser hears it is closed
    calm(Duration::from_millis(300), &AtomicBool::new(false));
    out
}

#[allow(clippy::too_many_arguments)]
fn with_window(
    env: &ICoreWebView2Environment,
    hwnd: HWND,
    url: &str,
    want: usize,
    until: Instant,
    stop: &AtomicBool,
    progress: &mut dyn FnMut(usize),
) -> Outcome {
    let (tx, rx) = mpsc::channel();
    let handler: ICoreWebView2CreateCoreWebView2ControllerCompletedHandler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |r, c| {
        let _ = tx.send(r.ok().and(c));
        Ok(())
    }));
    // InPrivate: nothing kept (the folder is deleted anyway)
    let asked = unsafe {
        match env.cast::<ICoreWebView2Environment10>().and_then(|e| e.CreateCoreWebView2ControllerOptions().map(|o| (e, o))) {
            Ok((e, o)) => {
                let _ = o.SetIsInPrivateModeEnabled(true);
                e.CreateCoreWebView2ControllerWithOptions(hwnd, &o, &handler)
            }
            Err(_) => env.CreateCoreWebView2Controller(hwnd, &handler),
        }
    };
    if asked.is_err() {
        return Outcome::NoEngine;
    }
    let Some(Some(controller)) = pump(&rx, until, stop) else { return if stop.load(Ordering::SeqCst) { Outcome::Stopped } else { Outcome::NoEngine } };
    let out = with_page(&controller, url, want, until, stop, progress);
    unsafe {
        let _ = controller.Close();
    }
    out
}

fn with_page(controller: &ICoreWebView2Controller, url: &str, want: usize, until: Instant, stop: &AtomicBool, progress: &mut dyn FnMut(usize)) -> Outcome {
    let Ok(view) = (unsafe { controller.CoreWebView2() }) else { return Outcome::NoEngine };
    unsafe {
        let _ = controller.SetBounds(RECT { left: 0, top: 0, right: 1280, bottom: 1800 });
        // "visible" inside a window that never is: the page draws its list as for a visitor
        let _ = controller.SetIsVisible(true);
        if let Ok(s) = view.Settings() {
            let _ = s.SetAreDefaultContextMenusEnabled(false);
            let _ = s.SetAreDefaultScriptDialogsEnabled(false);
            let _ = s.SetAreDevToolsEnabled(false);
            let _ = s.SetIsStatusBarEnabled(false);
            let _ = s.SetIsZoomControlEnabled(false);
        }
        if let Ok(v8) = view.cast::<ICoreWebView2_8>() {
            let _ = v8.SetIsMuted(true);
        }
        // a page that opens a window: refused
        let mut token = 0i64;
        let _ = view.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(|_, a| {
                if let Some(a) = a {
                    let _ = a.SetHandled(true);
                }
                Ok(())
            })),
            &mut token,
        );
        // a page that goes to another site (a redirect, a script): stopped; only the list's own site is read
        let home = origin(url);
        let _ = view.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, a| {
                if let Some(a) = a {
                    let mut p = PWSTR::null();
                    let to = if a.Uri(&mut p).is_ok() { webview2_com::take_pwstr(p) } else { String::new() };
                    if !may_go(&home, &to) {
                        let _ = a.SetCancel(true);
                    }
                }
                Ok(())
            })),
            &mut token,
        );
        // a download (a file the page or anything it calls would drop in the person's Downloads): refused, unseen
        if let Ok(v4) = view.cast::<ICoreWebView2_4>() {
            let _ = v4.add_DownloadStarting(
                &DownloadStartingEventHandler::create(Box::new(|_, a| {
                    if let Some(a) = a {
                        let _ = a.SetCancel(true);
                        let _ = a.SetHandled(true);
                    }
                    Ok(())
                })),
                &mut token,
            );
        }
        // the place, the camera, the microphone, notifications…: refused at once
        let _ = view.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(|_, a| {
                if let Some(a) = a {
                    let _ = a.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY);
                }
                Ok(())
            })),
            &mut token,
        );
        if view.Navigate(&HSTRING::from(url)).is_err() {
            return Outcome::NoList;
        }
    }
    let run = |script: &str| -> Option<String> {
        let (tx, rx) = mpsc::channel();
        let h = ExecuteScriptCompletedHandler::create(Box::new(move |r, s| {
            let _ = tx.send(r.ok().map(|_| s));
            Ok(())
        }));
        unsafe { view.ExecuteScript(&HSTRING::from(script), &h).ok()? };
        pump(&rx, Instant::now() + Duration::from_secs(10), stop).and_then(|r| r)
    };
    let mut rows: BTreeMap<usize, Row> = BTreeMap::new();
    let mut seen_grid = false;
    let started = Instant::now();
    let mut idle = 0;
    loop {
        if stop.load(Ordering::SeqCst) {
            return Outcome::Stopped;
        }
        if Instant::now() >= until {
            break;
        }
        calm(Duration::from_millis(if seen_grid { 450 } else { 700 }), stop);
        // the script's answer is a JSON text inside a JSON text
        let seen = run(READ).and_then(|s| serde_json::from_str::<String>(&s).ok()).and_then(|s| serde_json::from_str::<Seen>(&s).ok());
        let Some(seen) = seen else { continue };
        if !seen.grid {
            // no list yet: the page may still be coming; after 25 s, it will not
            if !seen_grid && started.elapsed() > Duration::from_secs(25) {
                return Outcome::NoList;
            }
            continue;
        }
        seen_grid = true;
        let before = rows.len();
        for r in seen.rows {
            if let Some(row) = sane(r)
                && !rows.contains_key(&row.pos)
            {
                rows.insert(row.pos, row);
            }
        }
        progress(rows.len());
        if rows.len() >= want {
            return Outcome::Rows { rows: rows.into_values().collect(), ended: true };
        }
        idle = if rows.len() > before { 0 } else { idle + 1 };
        // the bottom reached and nothing new for a while: the list says no more
        if seen.end && idle >= 6 {
            return Outcome::Rows { rows: rows.into_values().collect(), ended: true };
        }
        if idle >= 20 {
            break;
        }
        let _ = run(SCROLL);
        #[cfg(feature = "test-hook")]
        if let Some(f) = std::env::var_os("PLUME_MUSIC_PAGE_DEBUG") {
            use std::io::Write;
            let probe = run(PROBE).and_then(|s| serde_json::from_str::<String>(&s).ok()).unwrap_or_default();
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(f) {
                let _ = writeln!(f, "{:.1}s rows {} idle {idle} end {} {probe}", started.elapsed().as_secs_f32(), rows.len(), seen.end);
            }
        }
    }
    if rows.is_empty() && !seen_grid {
        return Outcome::NoList;
    }
    Outcome::Rows { rows: rows.into_values().collect(), ended: false }
}

/// "scheme://host[:port]" of an address, in lower case ("" when it has none).
fn origin(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else { return String::new() };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    // (a name and password before the host are not part of where it goes)
    let host = host.rsplit('@').next().unwrap_or(host);
    format!("{}://{}", scheme.to_ascii_lowercase(), host.to_ascii_lowercase())
}

/// The hidden page may go to `to`: its own site (the list's), or a blank page.
fn may_go(home: &str, to: &str) -> bool {
    to == "about:blank" || (!home.is_empty() && origin(to) == home)
}

/// A row that makes sense: a place, and a title or the song's link; a length that reads as one.
fn sane(r: SeenRow) -> Option<Row> {
    let id = r.id.filter(|i| i.len() == 22 && i.chars().all(|c| c.is_ascii_alphanumeric()));
    let title: String = r.t.chars().filter(|c| !c.is_control()).collect::<String>().trim().to_string();
    if r.p == 0 || r.p > 20_000 || (title.is_empty() && id.is_none()) {
        return None;
    }
    let dur = crate::yt::parse_clock(&r.d).filter(|d| *d > 0.0 && *d < 6.0 * 3600.0).unwrap_or(0.0);
    Some(Row { pos: r.p, title, artists: r.a.trim().to_string(), album: r.al.trim().to_string(), dur, id })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_the_hidden_page_may_go() {
        let home = origin("https://open.spotify.com/playlist/abc?si=1");
        assert_eq!(home, "https://open.spotify.com");
        assert!(may_go(&home, "https://open.spotify.com/playlist/other#x"));
        assert!(may_go(&home, "HTTPS://OPEN.SPOTIFY.COM/x"));
        assert!(may_go(&home, "about:blank"));
        for no in [
            "https://evil.example/",
            "http://open.spotify.com/x",
            "https://open.spotify.com.evil.example/",
            "https://open.spotify.com:444/",
            "https://evil.example/@open.spotify.com",
            "file:///C:/Windows",
            "javascript:alert(1)",
            "data:text/html,x",
            "",
        ] {
            assert!(!may_go(&home, no), "{no}");
        }
        assert!(!may_go("", "https://x/"), "no home: nowhere");
        assert_eq!(origin("http://127.0.0.1:5000/list"), "http://127.0.0.1:5000");
    }

    /// A tiny web server for the test below: answers each request with `answer(path)` and notes the paths asked.
    fn serve(answer: impl Fn(&str) -> (String, Vec<u8>) + Send + 'static) -> (u16, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = asked.clone();
        std::thread::spawn(move || {
            for c in l.incoming().flatten() {
                let mut c = c;
                let mut buf = [0u8; 4096];
                let n = c.read(&mut buf).unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]).into_owned();
                let path = head.split(' ').nth(1).unwrap_or("/").to_string();
                log.lock().unwrap().push(path.clone());
                let (headers, body) = answer(&path);
                let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n", body.len()).as_bytes());
                let _ = c.write_all(&body);
            }
        });
        (port, asked)
    }

    /// The hidden page can neither download a file, nor go to another site, nor be granted a permission (audit #5).
    /// Needs WebView2 on the PC and PLUME_MUSIC_WEBVIEW2_LOADER (the loader of webview2-com-sys); run by hand:
    /// `cargo test -p plume-music hidden_page_is_kept_in -- --ignored`.
    #[test]
    #[ignore]
    fn hidden_page_is_kept_in() {
        if loader_path().is_none() {
            eprintln!("no WebView2 loader (PLUME_MUSIC_WEBVIEW2_LOADER): skipped");
            return;
        }
        let tag = format!("fm-plume-dl-{}-{}", std::process::id(), crate::library::now());
        // (the request itself may reach the other site before WebView2 asks: what counts is that the page never
        // lands there, so no script of the page and none of ours runs there)
        let (away, away_asked) =
            serve(|_| ("Content-Type: text/html\r\n".into(), b"<html><body>away<script>fetch('/arrived')</script></body></html>".to_vec()));
        let file = format!("{tag}.bin");
        let page = format!(
            r#"<html><body>page<script>
setTimeout(() => {{ const a = document.createElement('a'); a.href = '/file'; a.download = '{file}'; document.body.appendChild(a); a.click(); }}, 300);
setTimeout(() => {{ fetch('/file2').then(r => r.blob()).then(b => {{ const a = document.createElement('a'); a.href = URL.createObjectURL(b); a.download = 'blob-{file}'; a.click(); }}); }}, 600);
navigator.geolocation.getCurrentPosition(() => fetch('/perm-granted'), () => fetch('/perm-denied'));
navigator.mediaDevices && navigator.mediaDevices.getUserMedia({{audio: true}}).then(() => fetch('/mic-granted'), () => fetch('/mic-denied'));
setTimeout(() => {{ location.href = 'http://127.0.0.1:{away}/away'; }}, 2500);
</script></body></html>"#
        );
        let (port, asked) = serve(move |path| match path {
            "/file" | "/file2" => ("Content-Type: application/octet-stream\r\nContent-Disposition: attachment\r\n".into(), vec![7u8; 4096]),
            _ => ("Content-Type: text/html\r\n".into(), page.clone().into_bytes()),
        });
        let profile = std::env::temp_dir().join(format!("plume-music-test-page-{}", std::process::id()));
        let stop = AtomicBool::new(false);
        let _ = read_list(&format!("http://127.0.0.1:{port}/list"), 10, Duration::from_secs(8), &profile, &stop, &mut |_| {});
        // where a download would go: the person's Downloads folder (a file found there is removed at once)
        let downloads = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join("Downloads");
        let mut landed = Vec::new();
        for e in std::fs::read_dir(&downloads).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if n.contains(&tag) {
                landed.push(n);
                let _ = std::fs::remove_file(e.path());
            }
        }
        let asked = asked.lock().unwrap().clone();
        let away_asked = away_asked.lock().unwrap().clone();
        eprintln!("asked {asked:?}, away {away_asked:?}, landed {landed:?}");
        assert!(asked.iter().any(|p| p == "/list"), "the page was read");
        assert!(landed.is_empty(), "no download reaches the Downloads folder: {landed:?}");
        assert!(!away_asked.iter().any(|p| p == "/arrived"), "the page never lands on another site: {away_asked:?}");
        assert!(!asked.iter().any(|p| p.ends_with("-granted")), "no permission granted: {asked:?}");
        assert!(asked.iter().any(|p| p == "/perm-denied"), "a permission asked is refused at once (not left waiting): {asked:?}");
        assert!(!profile.exists(), "the folder is removed after");
    }

    #[test]
    fn rows_that_make_sense() {
        let r = |p, t: &str, id: Option<&str>, d: &str| SeenRow {
            p,
            t: t.into(),
            a: "The Tin Boats".into(),
            al: "Harbour".into(),
            d: d.into(),
            id: id.map(String::from),
        };
        let ok = sane(r(3, " Paper Kettle ", Some("0123456789012345678901"), "3:45")).unwrap();
        assert_eq!((ok.pos, ok.title.as_str(), ok.dur, ok.id.as_deref()), (3, "Paper Kettle", 225.0, Some("0123456789012345678901")));
        assert!(sane(r(0, "x", None, "1:00")).is_none(), "no place");
        assert!(sane(r(4, "", None, "1:00")).is_none(), "neither a title nor a link");
        assert_eq!(sane(r(4, "", Some("0123456789012345678901"), "")).unwrap().dur, 0.0, "a link alone is enough");
        assert_eq!(sane(r(5, "Song", Some("bad"), "soon")).unwrap().id, None, "a link that is not a song's");
        let s: Seen = serde_json::from_str(r#"{"grid":true,"rows":[{"p":1,"t":"A","a":"B","al":"","d":"2:01","id":null}],"end":false}"#).unwrap();
        assert!(s.grid && s.rows.len() == 1 && !s.end);
    }
}
