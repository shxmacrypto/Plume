//! The engine (Microsoft Edge WebView2) seen as something that may refuse to start, stop or freeze: Plume Web always
//! ends up with a usable window, its tabs, and a word to the person.
//!
//! - It does not start: tried again for a few seconds, then a question (try again, or close Plume Web with its data as
//!   it was).
//! - It does not make the page of a tab: asked again by itself three times, then a bar offers it.
//! - A page's process stops: the page on screen is loaded again once, then a bar offers it; a page in the background
//!   comes back when its tab is chosen.
//! - A page no longer answers: a bar offers to stop it and load it again.
//! - The process of the interface stops: the interface is loaded again and gets the whole state back.
//! - The browser process stops (every view is dead): a new engine starts in the same windows, every tab is asleep
//!   except the ones on screen.
use super::*;

/// What the engine and its views tell about themselves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fall {
    Browser,
    Page,
    Frozen,
}

/// Views of an earlier engine keep talking for a moment: only the current number counts.
static AGE: AtomicU32 = AtomicU32::new(0);

/// Falls within this time count as one series.
const SERIES: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct State {
    /// the command line given to the engine at the start
    flags: String,
    falls: Vec<Instant>,
    ui_falls: Vec<Instant>,
    /// page to stop: its process is looked for among the engine's (Ev::Procs)
    pub stop: Option<u32>,
}

impl State {
    pub fn new(flags: String) -> Self {
        State { flags, ..Default::default() }
    }
}

/// Counts one more fall; true when there are more than `max` in the same minute.
fn too_many(l: &mut Vec<Instant>, max: usize) -> bool {
    let now = Instant::now();
    l.retain(|t| now.duration_since(*t) < SERIES);
    l.push(now);
    l.len() > max
}

fn fall_of(kind: COREWEBVIEW2_PROCESS_FAILED_KIND) -> Option<Fall> {
    Some(match kind {
        COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED => Fall::Browser,
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED => Fall::Page,
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE => Fall::Frozen,
        // a frame inside a page, the GPU, audio or network processes: the engine starts them again by itself
        _ => return None,
    })
}

/// Follows the processes behind a view (a tab, an overview, the interface of a window).
pub fn watch(core: &ICoreWebView2, p: &EventLoopProxy<Ev>, who: Who) {
    let (p, age, mut tok) = (p.clone(), AGE.load(Ordering::Relaxed), 0i64);
    unsafe {
        let _ = core.add_ProcessFailed(
            &ProcessFailedEventHandler::create(Box::new(move |_, args| {
                let Some(a) = args else { return Ok(()) };
                let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                a.ProcessFailedKind(&mut kind)?;
                if let Some(f) = fall_of(kind) {
                    let _ = p.send_event(Ev::Fall(who, f, age));
                }
                Ok(())
            })),
            &mut tok,
        );
    }
}

/// Lets the windows work for `t` (the engine's answers arrive through them).
pub fn nap(t: Duration) {
    let (_tx, rx) = std::sync::mpsc::channel::<()>();
    let _ = wry::wait_for_answer(&rx, t);
}

/// Waits for the end of the Plume Web that started this one (restart): the profile and `plume.json` are then free.
pub fn wait_for_end(pid: u32) {
    use windows::Win32::{
        Foundation::CloseHandle,
        System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
    };
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(h, 15_000);
            let _ = CloseHandle(h);
        }
    }
}

/// An engine runs on the profile of `dir`: Chromium keeps this file open, for itself, as long as it does.
fn in_use(dir: &std::path::Path) -> bool {
    std::fs::OpenOptions::new().write(true).open(dir.join("EBWebView").join("lockfile")).is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound)
}

/// Before the first view of an engine: the one before (Plume Web just closed, or it stopped) may still be ending. Asked for a view at that
/// moment it never answers, and its files (what the start changes in the profile) are not free.
pub fn wait_for_profile(dir: &std::path::Path) {
    let t0 = Instant::now();
    while in_use(dir) && t0.elapsed() < Duration::from_secs(35) {
        nap(Duration::from_millis(150));
    }
}

pub fn code(e: &wry::Error) -> windows::core::HRESULT {
    match e {
        wry::Error::WebView2Error(webview2_com::Error::WindowsError(e)) => e.code(),
        _ => windows::Win32::Foundation::E_FAIL,
    }
}

const MISSING: [u32; 2] = [0x8007_0002, 0x8007_0003]; // file or folder not found: no engine on this PC
const TIMEOUT: u32 = 0x8007_05B4;

/// Makes the first view of an engine. A refusal is often short (the engine of the Plume Web that just closed is still
/// ending, or is being updated): asked again for eight seconds, then the person decides. None: they gave up.
pub fn start(owner: isize, mut make: impl FnMut() -> wry::Result<WebView>) -> Option<WebView> {
    let mut t0 = Instant::now();
    loop {
        let c = match make() {
            Ok(v) => return Some(v),
            Err(e) => code(&e).0 as u32,
        };
        if !MISSING.contains(&c) && c != TIMEOUT && t0.elapsed() < Duration::from_secs(8) {
            nap(Duration::from_millis(400));
            continue;
        }
        let msg = if MISSING.contains(&c) {
            i18n::tr(
                "Plume Web needs Microsoft Edge WebView2 to show web pages, and it is missing on this PC. Install “WebView2 Runtime” from Microsoft's website, then try again.",
            )
        } else {
            i18n::tr(
                "Plume Web could not start the engine that shows web pages (Microsoft Edge WebView2). Your tabs and favorites are safe.\n\nWindows may be updating it, or another program may be using Plume Web's data. If this happens again, restart the PC.",
            )
        };
        if !ask_retry(owner, &format!("{msg}\n\n(0x{c:08X})")) {
            return None;
        }
        t0 = Instant::now();
    }
}

/// How long after each refusal (ms) the page of a tab is asked for again.
const AGAIN: [u64; 3] = [300, 1_500, 5_000];

/// When to ask again, by itself, for a page refused `tries` times before with the error `c`; None: the person decides.
/// (no answer at all has already lasted long: one more time only)
fn again(tries: u8, c: u32) -> Option<Duration> {
    let max = if c == TIMEOUT { 1 } else { AGAIN.len() };
    AGAIN[..max].get(tries as usize).map(|ms| Duration::from_millis(*ms))
}

/// Test builds: the first `PLUME_TEST_NOVIEW` pages asked for are refused, and every refusal, true or not, is a line of
/// the file `PLUME_TEST_VIEWS`.
#[cfg(feature = "test-hook")]
pub fn refuse(built: wry::Result<WebView>) -> wry::Result<WebView> {
    use std::io::Write;
    static ASKED: AtomicU32 = AtomicU32::new(0);
    let n: u32 = std::env::var("PLUME_TEST_NOVIEW").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let asked = ASKED.fetch_add(1, Ordering::Relaxed);
    let built = if asked < n { Err(wry::Error::WebView2Error(webview2_com::Error::WindowsError(windows::Win32::Foundation::E_ABORT.into()))) } else { built };
    if let (Err(e), Some(f)) = (&built, std::env::var_os("PLUME_TEST_VIEWS"))
        && let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(f)
    {
        let _ = writeln!(f, "{} {asked} 0x{:08X} {e:?}", now_ms(), code(e).0);
    }
    built
}

pub fn ask_retry(owner: isize, msg: &str) -> bool {
    let owner = (owner != 0).then_some(HWND(owner as _));
    unsafe { MessageBoxW(owner, &HSTRING::from(msg), w!("Plume"), MB_RETRYCANCEL | MB_ICONWARNING | MB_SETFOREGROUND) == IDRETRY }
}

impl App {
    pub fn on_fall(&mut self, who: Who, f: Fall, age: u32) {
        if age != AGE.load(Ordering::Relaxed) {
            return; // a view of an engine already replaced
        }
        match (f, who) {
            (Fall::Browser, _) => self.engine_again(true),
            (Fall::Page, Who::Win(w)) => self.ui_again(w),
            (Fall::Page, Who::Tab(id)) => self.page_fell(id),
            // the interface has nothing long to do: stopped, it comes back through `ui_again`
            (Fall::Frozen, Who::Win(_)) => {}
            (Fall::Frozen, Who::Tab(id)) => {
                if self.focus_tab(id)
                    && let Some(i) = self.idx(id).filter(|i| self.on_screen(*i) && self.tabs[*i].info.is_none())
                {
                    self.tabs[i].info = Some(json!({"k": "hung"}));
                    self.push();
                }
            }
        }
    }

    /// The engine did not make the page of the tab `i`: a refusal is often short, so it is asked again a little later;
    /// after a few times, a bar offers it.
    pub fn no_view(&mut self, i: usize, e: &wry::Error) {
        let t = &mut self.tabs[i];
        let Some(wait) = again(t.tries, code(e).0 as u32) else {
            (t.tries, t.loading) = (0, false);
            t.info = Some(json!({"k": "noview"}));
            return;
        };
        t.tries += 1;
        t.loading = true;
        let (id, p) = (t.id, self.proxy.clone());
        std::thread::spawn(move || {
            std::thread::sleep(wait);
            let _ = p.send_event(Ev::Do(Box::new(move |a: &mut App| a.view_again(id))));
        });
    }

    /// The engine made the page of the tab `i`.
    pub fn has_view(&mut self, i: usize) {
        let t = &mut self.tabs[i];
        t.tries = 0;
        if t.info.as_ref().is_some_and(|x| x["k"] == "noview") {
            t.info = None;
        }
    }

    fn view_again(&mut self, id: u32) {
        // (a tab of a space that is not shown is not found by `focus_tab`: its page is asked for when it is chosen)
        if !self.focus_tab(id) {
            return;
        }
        let Some(i) = self.idx(id).filter(|i| self.tabs[*i].view.is_none() && !self.tabs[*i].url.is_empty() && !internal(&self.tabs[*i].url)) else {
            return;
        };
        self.build_view(i);
        if self.tabs[i].view.is_some() {
            if self.on_screen(i) {
                self.tabs[i].auto_muted = false;
                self.relayout();
                // (never while something is being typed in the address bar)
                if i == self.active
                    && menus::BAR.load(Ordering::Relaxed) != self.wid
                    && let Some(v) = &self.tabs[i].view
                {
                    let _ = v.focus();
                }
            } else {
                self.bg_mute(i);
                self.sleep(i);
            }
        }
        self.push();
    }

    pub fn on_screen(&self, i: usize) -> bool {
        i == self.active || self.x.split.is_some_and(|sp| sp.a == self.tabs[i].id || sp.b == self.tabs[i].id)
    }

    fn page_fell(&mut self, id: u32) {
        let Some(t) = self.every_tab_mut().find(|t| t.id == id) else { return };
        t.still();
        t.dead = true;
        // (a tab of a space that is not shown is not found by `focus_tab`: it comes back with its space)
        if !self.focus_tab(id) {
            return;
        }
        let Some(i) = self.idx(id).filter(|i| self.on_screen(*i)) else { return self.push() };
        let again = self.tabs[i].fell.replace(Instant::now()).is_some_and(|t| t.elapsed() < SERIES);
        if again {
            self.tabs[i].info = Some(json!({"k": "crash"}));
        } else {
            self.revive(i);
            self.toast("page-crash");
        }
        self.push();
    }

    /// Loads again, by its address, a page whose process stopped (never a form sent twice).
    pub fn revive(&mut self, i: usize) {
        let t = &mut self.tabs[i];
        t.dead = false;
        if let Some(v) = &t.view {
            let _ = v.load_url(&t.url);
        }
    }

    /// The process of the interface stopped: its page is loaded again, "ready" then brings everything back.
    fn ui_again(&mut self, wid: u32) {
        if !self.focus_win(wid) {
            return;
        }
        self.ui_ready = false;
        self.overlay = false;
        self.ovr_rects.clear();
        self.x.tip.clear();
        self.dev.close();
        // (`plume://` is only understood when a view is made: this is what it becomes there)
        if too_many(&mut self.engine.ui_falls, 3) || self.ui.load_url("http://plume.ui/").is_err() {
            return self.engine_again(false);
        }
        self.relayout();
    }

    /// A new engine in the same windows: the browser process `stopped` and every view died with it, or the interface
    /// keeps falling (the process then goes on, and the new views join it).
    pub fn engine_again(&mut self, stopped: bool) {
        AGE.fetch_add(1, Ordering::Relaxed);
        if too_many(&mut self.engine.falls, 3)
            && !ask_retry(
                self.window.hwnd(),
                i18n::tr(
                    "The engine that shows web pages (Microsoft Edge WebView2) keeps stopping. Your tabs and favorites are safe.\n\nTry again, or close Plume Web?",
                ),
            )
        {
            self.quit = true;
            return;
        }
        // nothing of the old engine answers any more
        DLS.with(|m| m.borrow_mut().clear());
        DL_WAIT.with(|m| m.borrow_mut().clear());
        DL_CUT.with(|m| m.borrow_mut().clear());
        for d in self.downloads.iter_mut().filter(|d| d["state"] == "run" && d["media"] != true) {
            d["state"] = json!("fail");
        }
        self.dl_keep.clear();
        self.popwins.clear();
        self.cont_ext.clear();
        self.engine.stop = None;
        if let Some(d) = self.ext_swap.take() {
            ext::swap_back(&d);
        }
        let first = self.wid;
        let wins: Vec<u32> = self.others.iter().map(|w| w.wid).chain([first]).collect();
        for w in &wins {
            self.focus_win(*w);
            self.ui_ready = false;
            self.overlay = false;
            self.popup = None;
            self.sidep = None;
            self.sidep_ext = Value::Null;
            self.side_r = 0.0;
            self.x.split = None;
            self.x.peek = None;
            self.x.peek_url.clear();
            self.x.tip.clear();
            self.dev.close();
            self.leave_page_fs();
        }
        for t in self.every_tab_mut() {
            t.still();
            t.view = None;
            t.dead = false;
            t.cfg_js.clear();
        }
        // (a stopped engine may hold the profile for a while: a new one would leave without a word)
        if stopped {
            wait_for_profile(&setup::data_dir());
        }
        // the current window first: its interface brings the engine, the others share it
        let (win, ctx, proxy, wid) = (&self.window, &mut self._ctx, &self.proxy, self.wid);
        let (flags, ext_on) = (self.engine.flags.clone(), self.ext_on);
        let made = start(win.hwnd(), || {
            let base = WebViewBuilder::new_with_web_context(ctx).with_additional_browser_args(&flags).with_browser_extensions_enabled(ext_on);
            build_ui(win, base, proxy, wid)
        });
        let Some(ui) = made else {
            self.quit = true;
            return;
        };
        self.env = ui.environment();
        self.ui = ui;
        self.apply_profile();
        for w in &wins {
            self.focus_win(*w);
            if *w != first {
                let (win, env, proxy) = (&self.window, self.env.clone(), &self.proxy);
                match start(win.hwnd(), || build_ui(win, WebViewBuilder::new().with_environment(env.clone()), proxy, *w)) {
                    Some(ui) => self.ui = ui,
                    None => {
                        self.quit = true;
                        return;
                    }
                }
            }
            let _ = self.ui.zoom(self.ui_scale());
            let a = self.active.min(self.tabs.len().saturating_sub(1));
            self.active = usize::MAX;
            self.activate(a);
        }
        self.bar(json!({"k": "engine"}));
        self.refresh_exts();
    }

    /// The page `id` is stopped: its process is found among the engine's, then ended; `page_fell` loads it again.
    pub fn stop_page(&mut self, id: u32) {
        self.engine.stop = Some(id);
        self.poll_procs();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use windows::Win32::Foundation::{E_ABORT, ERROR_TIMEOUT};

    #[test]
    fn an_answer_ends_the_wait() {
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(7).unwrap();
        assert_eq!(wry::wait_for_answer(&rx, Duration::from_secs(5)).unwrap(), 7);
    }

    /// The handler let go without being called (the engine stopped during its start): the wait used to last for ever.
    #[test]
    fn a_handler_let_go_ends_the_wait_at_once() {
        let (tx, rx) = mpsc::channel::<()>();
        drop(tx);
        let t0 = Instant::now();
        assert_eq!(wry::wait_for_answer(&rx, Duration::from_secs(20)).unwrap_err().code(), E_ABORT);
        assert!(t0.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn silence_ends_the_wait_at_its_limit() {
        let (_tx, rx) = mpsc::channel::<()>();
        let t0 = Instant::now();
        let e = wry::wait_for_answer(&rx, Duration::from_millis(300)).unwrap_err();
        assert_eq!(e.code(), ERROR_TIMEOUT.to_hresult());
        assert_eq!(e.code().0 as u32, TIMEOUT);
        assert!(t0.elapsed() >= Duration::from_millis(300) && t0.elapsed() < Duration::from_secs(5));
    }

    /// The end of the program, asked during a wait, is still there for the real loop.
    #[test]
    fn the_end_of_the_program_is_kept_for_the_loop() {
        std::thread::spawn(|| {
            let (_tx, rx) = mpsc::channel::<()>();
            unsafe { PostQuitMessage(3) };
            assert_eq!(wry::wait_for_answer(&rx, Duration::from_secs(20)).unwrap_err().code(), E_ABORT);
            let mut msg = MSG::default();
            assert!(unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool());
            assert_eq!((msg.message, msg.wParam.0), (WM_QUIT, 3));
        })
        .join()
        .unwrap();
    }

    #[test]
    fn a_profile_in_use_is_noticed() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = std::env::temp_dir().join(format!("plume-inuse-{}", std::process::id()));
        assert!(!in_use(&d), "a first start");
        std::fs::create_dir_all(d.join("EBWebView")).unwrap();
        assert!(!in_use(&d));
        let lock = std::fs::OpenOptions::new().write(true).create(true).truncate(true).share_mode(0).open(d.join("EBWebView").join("lockfile")).unwrap();
        assert!(in_use(&d));
        drop(lock);
        assert!(!in_use(&d), "left by a crash");
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// A page the engine refuses is asked for again by itself, but not for ever.
    #[test]
    fn a_refused_page_is_asked_for_again() {
        let ms = |tries, c| again(tries, c).map(|d| d.as_millis());
        assert_eq!((ms(0, E_ABORT.0 as u32), ms(2, E_ABORT.0 as u32), ms(3, E_ABORT.0 as u32)), (Some(300), Some(5_000), None));
        assert_eq!((ms(0, TIMEOUT), ms(1, TIMEOUT)), (Some(300), None), "silence");
    }

    #[test]
    fn a_series_of_falls_is_noticed() {
        let mut l = vec![];
        assert!(!too_many(&mut l, 2) && !too_many(&mut l, 2) && too_many(&mut l, 2));
        l.iter_mut().for_each(|t| *t -= SERIES);
        assert!(!too_many(&mut l, 2), "older falls no longer count");
    }

    #[test]
    fn only_what_the_engine_does_not_repair_is_handled() {
        assert_eq!(fall_of(COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED), Some(Fall::Browser));
        assert_eq!(fall_of(COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED), Some(Fall::Page));
        assert_eq!(fall_of(COREWEBVIEW2_PROCESS_FAILED_KIND_GPU_PROCESS_EXITED), None);
        assert_eq!(fall_of(COREWEBVIEW2_PROCESS_FAILED_KIND_FRAME_RENDER_PROCESS_EXITED), None);
    }
}
