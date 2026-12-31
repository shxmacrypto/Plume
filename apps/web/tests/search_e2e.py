# -*- coding: utf-8 -*-
"""Search engines in the real Plume Web window (WebView2): the query typed in each place where one searches arrives
intact at a FAKE engine on 127.0.0.1, and nothing is sent while typing.

A copy of the given plume.exe (with WebView2Loader.dll next to it: Defender trap) runs on a throwaway LOCALAPPDATA and
APPDATA (its own plume.json: a custom engine "Fake" = http://127.0.0.1:9541/find?q=%s&src=plume), no update feed, the
WebView2 debug port on 127.0.0.1:9540 only, and every host name except localhost and 127.0.0.1 resolving to nothing
(--host-resolver-rules): nothing leaves the machine. The window is shown without activation; typing, keys and clicks
go through the debug port (Input.*). Closed by WM_CLOSE to its own windows (by process id), killed by id if it hangs.

    python search_e2e.py <plume.exe> <out-dir>        (WV2_LOADER=<path of WebView2Loader.dll> if not next to the exe)
Prints PASS/FAIL per check; screenshots go to <out-dir>.
"""
import base64, ctypes, http.server, json, os, shutil, subprocess, sys, threading, time, urllib.parse
from ctypes import wintypes

sys.stdout.reconfigure(encoding="utf-8")
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "security"))
import cdpws  # noqa: E402

EXE = os.path.abspath(sys.argv[1])
OUT = os.path.abspath(sys.argv[2])
CDP, ENG, SITE, FEED = 9540, 9541, 9542, 9549
ROOT = os.path.join(os.environ["TEMP"], "plume-200", "search-e2e")
os.makedirs(OUT, exist_ok=True)
user32 = ctypes.windll.user32
RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append((name, bool(ok)))
    print(("PASS" if ok else "FAIL"), name, "--", detail, flush=True)


if b"LogonUI.exe" in subprocess.run(["tasklist", "/FI", "IMAGENAME eq LogonUI.exe"], capture_output=True).stdout:
    raise SystemExit("the session is locked: no pixels")

# ------------------------------------------------------------------ fake engine and a site with a search form
HITS = []  # (port, raw path with query)
LOCK = threading.Lock()
SITE_PAGE = ("<!doctype html><html><head><meta charset=utf-8><title>Fake site</title></head><body style='font:20px sans-serif'>"
             "<form role=search action='/s'><input type=search name=query><input type=hidden name=lang value=fr><button>Go</button></form>"
             "<p id=sel style='font-size:28px'>chat noir</p></body></html>").encode()


def handler(port):
    class H(http.server.BaseHTTPRequestHandler):
        def log_message(self, *a):
            pass

        def do_GET(self):
            if not self.path.startswith("/favicon"):
                with LOCK:
                    HITS.append((port, self.path))
            body = SITE_PAGE if (port == SITE and self.path.startswith("/form")) else ("<!doctype html><title>Results</title><h1>results %s</h1>" % port).encode()
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
    return H


for port in (ENG, SITE):
    srv = http.server.ThreadingHTTPServer(("127.0.0.1", port), handler(port))
    srv.daemon_threads = True
    threading.Thread(target=srv.serve_forever, daemon=True).start()


def hits(port):
    with LOCK:
        return [p for (pt, p) in HITS if pt == port]


def wait_hit(port, n0, path, timeout=8.0):
    end = time.time() + timeout
    while time.time() < end:
        h = [p for p in hits(port)[n0:] if p.startswith(path)]
        if h:
            return h[0]
        time.sleep(0.15)
    return None


def query_of(raw, key="q"):
    return urllib.parse.parse_qs(urllib.parse.urlsplit(raw).query, keep_blank_values=True).get(key, [None])[0]


# ------------------------------------------------------------------ sandbox
shutil.rmtree(ROOT, ignore_errors=True)
app = os.path.join(ROOT, "app")
os.makedirs(app)
shutil.copy(EXE, os.path.join(app, "plume.exe"))
shutil.copy(os.environ.get("WV2_LOADER") or os.path.join(os.path.dirname(EXE), "WebView2Loader.dll"), app)
data = os.path.join(ROOT, "local", "Plume")
os.makedirs(data)
cfg = {"onboarded": True, "lang": "en", "theme": "dark", "defAsk": False, "restore": False, "mode": "full", "updAuto": False, "updates": False,
       "palette": True, "search": "custom", "searchName": "Fake", "searchUrl": "http://127.0.0.1:%d/find?q=%%s&src=plume" % ENG,
       "sleepWl": True, "sleepList": ["127.0.0.1:%d" % SITE]}
open(os.path.join(data, "plume.json"), "w", encoding="utf-8").write(json.dumps({"cfg": cfg}))
# uBlock Origin Lite (src/ubol.rs) counts as already decided here: otherwise any build would download it from GitHub
os.makedirs(os.path.join(data, "extensions"), exist_ok=True)
open(os.path.join(data, "extensions", "ubol.json"), "w", encoding="utf-8").write('{"done": true, "auto": false}')
rules = "MAP * ~NOTFOUND, EXCLUDE localhost, EXCLUDE 127.0.0.1"
env = dict(os.environ, LOCALAPPDATA=os.path.join(ROOT, "local"), APPDATA=os.path.join(ROOT, "roaming"), PLUME_SUITE_LANG="en",
           PLUME_UPDATE_FEED="http://127.0.0.1:%d/latest.json" % FEED,
           WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=%d --remote-debugging-address=127.0.0.1 --disable-renderer-backgrounding --disable-backgrounding-occluded-windows "--host-resolver-rules=%s"' % (CDP, rules))
si = subprocess.STARTUPINFO()
si.dwFlags |= subprocess.STARTF_USESHOWWINDOW
si.wShowWindow = 4  # SW_SHOWNOACTIVATE
proc = subprocess.Popen([os.path.join(app, "plume.exe")], env=env, startupinfo=si, stdout=subprocess.DEVNULL,
                        stderr=open(os.path.join(ROOT, "stderr.txt"), "w"))
print("plume pid", proc.pid, flush=True)


def loop_window(h):
    """The event loop's own hidden window (0 x 0, yet 'visible'): closed, Plume would never end."""
    c = ctypes.create_unicode_buffer(64)
    user32.GetClassNameW(h, c, 64)
    return c.value == "Tao Thread Event Target"


def windows_of(pid):
    found = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def each(h, _):
        p = wintypes.DWORD()
        user32.GetWindowThreadProcessId(h, ctypes.byref(p))
        if p.value == pid and user32.IsWindowVisible(h) and not loop_window(h):
            found.append(h)
        return True

    user32.EnumWindows(each, 0)
    return found


def all_windows():
    found = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def each(h, _):
        if user32.IsWindowVisible(h):
            found.append(h)
        return True

    user32.EnumWindows(each, 0)
    return found


def class_of(h):
    b = ctypes.create_unicode_buffer(128)
    user32.GetClassNameW(h, b, 128)
    return b.value


def ui_targets():
    return [t for t in cdpws.targets(CDP) if "plume.ui/" in t.get("url", "")]


SESS = {}


def ui_session(private=False):
    for t in ui_targets():
        key = t["id"]
        if key not in SESS:
            SESS[key] = cdpws.Session(t["webSocketDebuggerUrl"])
        s = SESS[key]
        if bool(s.eval("!!S.priv || document.body.classList.contains('priv') || !!(S.tabs.find(t=>t.id===S.a)||{}).p")) == private:
            return s
    return None


def shot(s, name):
    r = s.call("Page.captureScreenshot", {"format": "png"})
    path = os.path.join(OUT, name + ".png")
    open(path, "wb").write(base64.b64decode(r["result"]["data"]))
    print("  shot", path, flush=True)


def type_text(s, text):
    s.call("Input.insertText", {"text": text})


def key(s, name, vk):
    for t in ("keyDown", "keyUp"):
        s.call("Input.dispatchKeyEvent", {"type": t, "key": name, "code": name, "windowsVirtualKeyCode": vk, "nativeVirtualKeyCode": vk})


def click(s, x, y, button="left"):
    for t in ("mousePressed", "mouseReleased"):
        s.call("Input.dispatchMouseEvent", {"type": t, "x": x, "y": y, "button": button, "clickCount": 1})


def center(s, sel):
    r = s.eval("(()=>{const e=document.querySelector(%s);if(!e)return null;const b=e.getBoundingClientRect();return [b.x+b.width/2,b.y+b.height/2]})()" % json.dumps(sel))
    return r


QUERIES = ["été à Noël", "c++ & c#", "100% sûr", "🦊 renard", "a=b?c/d", "%s %s", "l'œuf « dur »", "日本語 検索"]

try:
    time.sleep(16)  # first DevTools call after ~15 s (startup freeze trap)
    ui = None
    for _ in range(20):
        try:
            ui = ui_session(False)
            if ui:
                break
        except Exception:
            pass
        time.sleep(1)
    check("interface reachable", ui is not None)
    check("custom engine shown in the address bar", ui.eval("$('q').placeholder") == "Search Fake or type a URL", ui.eval("$('q').placeholder"))

    # 0. nothing is sent while typing (no remote suggestions): type, wait, count, then leave
    n0e, n0s = len(hits(ENG)), len(hits(SITE))
    ui.eval("$('q').focus()")
    time.sleep(0.3)
    type_text(ui, "secret words typed")
    time.sleep(3)
    check("typing sends nothing to the engine", len(hits(ENG)) == n0e and len(hits(SITE)) == n0s, "engine hits %d" % (len(hits(ENG)) - n0e))
    key(ui, "Escape", 27)
    time.sleep(0.5)

    # 1. the address bar, each query
    for q in QUERIES:
        n0 = len(hits(ENG))
        ui.eval("$('q').focus()")
        time.sleep(0.25)
        ui.eval("$('q').value=''")
        type_text(ui, q)
        time.sleep(0.2)
        key(ui, "Enter", 13)
        raw = wait_hit(ENG, n0, "/find")
        if raw is None:  # (what the interface was doing)
            print("  state:", ui.eval("JSON.stringify([mode, $('q').value, document.activeElement.id, S.info, S.a, S.tabs.map(t => [t.id, t.u, t.l])])"), flush=True)
        check("address bar: %r arrives intact" % q, raw is not None and query_of(raw) == q and query_of(raw, "src") == "plume", raw)

    # 2. the new tab page: its search box (click) then type
    ui.eval("send('new')")
    time.sleep(1.5)
    c = center(ui, "[data-fake]")
    shot(ui, "ntp-en-dark-custom")
    n0 = len(hits(ENG))
    if c:
        click(ui, c[0], c[1])
        time.sleep(0.4)
        type_text(ui, "page nouvelle été")
        key(ui, "Enter", 13)
    raw = wait_hit(ENG, n0, "/find")
    check("new tab page: query arrives intact", raw is not None and query_of(raw) == "page nouvelle été", raw)

    # 3. the palette: the "Search … for" row (a real search even for a text that looks like an address)
    n0 = len(hits(ENG))
    ui.eval("openPalette()")
    time.sleep(0.6)
    type_text(ui, "node.js")
    time.sleep(0.5)
    idx = ui.eval("PAL.items.findIndex(x=>x.label.startsWith('Search Fake for'))")
    c = center(ui, '#palres [data-k="%s"]' % idx) if idx is not None and idx >= 0 else None
    if c:
        click(ui, c[0], c[1])
    raw = wait_hit(ENG, n0, "/find")
    check("palette: 'node.js' searched, not opened as a site", raw is not None and query_of(raw) == "node.js", raw)

    # 4. "Add this site's search": read from the open page's form, no new request; the person saves it
    ui.eval("send('go',{u:'http://127.0.0.1:%d/form'})" % SITE)
    time.sleep(2.5)
    n0s = len(hits(SITE))
    ui.eval("featAction('se-add',{},0)")
    time.sleep(2.0)
    got = ui.eval("[mode, $('srchu')&&$('srchu').value, $('srchn')&&$('srchn').value]")
    check("site search found in the page form", got == ["set", "http://127.0.0.1:%d/s?query=%%s&lang=fr" % SITE, "127.0.0.1"], got)
    check("site search made no request", len(hits(SITE)) == n0s, "%d new" % (len(hits(SITE)) - n0s))
    shot(ui, "settings-site-search-en-dark")
    ui.eval("$('srchn').value='Fake site';$('srchn').dispatchEvent(new Event('input'));$('srchf').requestSubmit()")
    time.sleep(1.0)
    check("site search saved", ui.eval("[C().search,C().searchName,C().searchUrl]") == ["custom", "Fake site", "http://127.0.0.1:%d/s?query=%%s&lang=fr" % SITE])
    ui.eval("setMode(null)")
    n0 = len(hits(SITE))
    ui.eval("$('q').focus()")
    time.sleep(0.25)
    type_text(ui, "chat & souris")
    key(ui, "Enter", 13)
    raw = wait_hit(SITE, n0, "/s")
    check("address bar uses the saved site search", raw is not None and query_of(raw, "query") == "chat & souris" and query_of(raw, "lang") == "fr", raw)

    # 5. the page context menu on selected text: right click, our item first; chosen by keyboard on the menu
    ui.eval("send('set',{k:'searchUrl',v:'http://127.0.0.1:%d/find?q=%%s&src=plume'});send('set',{k:'searchName',v:'Fake'})" % ENG)
    ui.eval("send('go',{u:'http://127.0.0.1:%d/form'})" % SITE)
    time.sleep(2.5)
    page = cdpws.session(CDP, "127.0.0.1:%d/form" % SITE)
    page.eval("(()=>{const r=document.createRange();r.selectNodeContents(document.getElementById('sel'));const s=getSelection();s.removeAllRanges();s.addRange(r);return s.toString()})()")
    c = center(page, "#sel")
    before = set(all_windows())  # the menu belongs to WebView2's browser process, not to plume.exe
    n0, ntabs = len(hits(ENG)), ui.eval("S.tabs.length")
    page.call("Input.dispatchMouseEvent", {"type": "mousePressed", "x": c[0], "y": c[1], "button": "right", "clickCount": 1})
    page.call("Input.dispatchMouseEvent", {"type": "mouseReleased", "x": c[0], "y": c[1], "button": "right", "clickCount": 1})
    time.sleep(1.5)
    menus = [h for h in all_windows() if h not in before and class_of(h).startswith("Chrome_WidgetWin")]
    shot_ok = False
    if menus:
        try:
            from PIL import ImageGrab
            r = wintypes.RECT()
            user32.GetWindowRect(menus[0], ctypes.byref(r))
            ImageGrab.grab(bbox=(r.left, r.top, r.right, r.bottom), all_screens=True).save(os.path.join(OUT, "context-menu-en.png"))
            shot_ok = True
        except Exception as e:
            print("  menu grab:", e)
        # the menu has the keyboard: Down selects the first item (ours), Enter runs it
        for vk in (0x28, 0x0D):
            user32.PostMessageW(menus[0], 0x0100, vk, 0)
            time.sleep(0.15)
            user32.PostMessageW(menus[0], 0x0101, vk, 0)
            time.sleep(0.3)
    raw = wait_hit(ENG, n0, "/find", 6)
    check("context menu opened over the selection", bool(menus), "%d new window(s), picture %s" % (len(menus), shot_ok))
    check("context menu: 'chat noir' searched in a new tab", raw is not None and query_of(raw) == "chat noir" and ui.eval("S.tabs.length") == ntabs + 1, raw)
    for h in [h for h in all_windows() if h not in before and class_of(h).startswith("Chrome_WidgetWin")]:
        user32.PostMessageW(h, 0x0100, 0x1B, 0)  # Escape, if the menu is still open
    page.close()

    # 6. a private window uses the same engine
    ui.eval("send('private')")
    time.sleep(4)
    pv = None
    for _ in range(10):
        pv = ui_session(True)
        if pv:
            break
        time.sleep(1)
    n0 = len(hits(ENG))
    if pv:
        pv.eval("$('q').focus()")
        time.sleep(0.3)
        type_text(pv, "privé 🦊")
        key(pv, "Enter", 13)
    raw = wait_hit(ENG, n0, "/find")
    check("private window: query arrives intact", pv is not None and raw is not None and query_of(raw) == "privé 🦊", raw)

    # 7. the Plume engine: the DuckDuckGo address with Plume's colours, dark and light, accent followed (no network: blocked)
    ui.eval("send('set',{k:'search',v:'plume'})")
    time.sleep(0.6)
    for theme, acc in (("dark", "#30d158"), ("light", "#ff9f0a")):
        ui.eval("send('set',{k:'theme',v:'%s'});send('set',{k:'accent',v:'%s'})" % (theme, acc))
        time.sleep(0.8)
        ui.eval("$('q').focus()")
        time.sleep(0.25)
        type_text(ui, "météo Paris")
        key(ui, "Enter", 13)
        time.sleep(2.5)
        u = ui.eval("(S.tabs.find(t=>t.id===S.a)||{}).u") or ""
        want_bg = "1c1c1e" if theme == "dark" else "f2f2f7"
        ok = u.startswith("https://duckduckgo.com/?q=m%C3%A9t%C3%A9o+Paris&") and ("k7=" + want_bg) in u and ("k9=" + acc[1:]) in u and "k1=" not in u
        check("Plume engine (%s): DuckDuckGo address with Plume's colours" % theme, ok, u)
        check("Plume engine (%s): the address bar names DuckDuckGo" % theme, ui.eval("$('q').placeholder") == "Search DuckDuckGo or type a URL")
    ui.eval("send('set',{k:'accent',v:'#0a84ff'})")

    # 8. pictures: the setting (custom), the first-run choice and the new tab page, English and French, dark and light
    ui.eval("send('set',{k:'search',v:'custom'})")
    for lang in ("en", "fr"):
        for theme in ("dark", "light"):
            ui.eval("send('set',{k:'lang',v:'%s'});send('set',{k:'theme',v:'%s'})" % (lang, theme))
            time.sleep(0.8)
            ui.eval("send('new')")
            time.sleep(1.2)
            ui.eval("setMode(null)")
            time.sleep(0.5)
            shot(ui, "ntp-%s-%s" % (lang, theme))
            ui.eval("SET.sec='general';SET.find='';SRCH.err='';setMode('set')")
            time.sleep(0.8)
            shot(ui, "settings-custom-%s-%s" % (lang, theme))
            ui.eval("$('srchu').value='javascript:alert(%s)';$('srchu').dispatchEvent(new Event('input'));$('srchf').requestSubmit()")
            time.sleep(0.6)
            shot(ui, "settings-error-%s-%s" % (lang, theme))
            ui.eval("SRCH.err='';SRCH.edit=false;$('srchsel').focus();$('srchsel').value='plume';$('srchsel').dispatchEvent(new Event('change',{bubbles:true}))")
            time.sleep(0.8)
            shot(ui, "settings-plume-%s-%s" % (lang, theme))
            ui.eval("send('set',{k:'search',v:'custom'});setMode(null)")
            time.sleep(0.5)
        # first run (always dark, like the rest of the welcome screens)
        ui.eval("send('ov',{v:true});Object.assign(ONB,{on:true,step:1,se:true,se2:''});$('onb').classList.add('on');renderOnb()")
        time.sleep(1.0)
        shot(ui, "first-run-search-%s" % lang)
        ui.eval("ONB.on=false;$('onb').classList.remove('on');send('ov',{v:false,f:false})")
        time.sleep(0.4)
finally:
    for s in SESS.values():
        s.close()
    for h in windows_of(proc.pid):
        user32.PostMessageW(h, 0x0010, 0, 0)
    try:
        proc.wait(20)
    except Exception:
        print("did not close in 20 s: killed by its process id", flush=True)
        subprocess.run(["taskkill", "/PID", str(proc.pid), "/T", "/F"], capture_output=True)
    print("stderr:", open(os.path.join(ROOT, "stderr.txt"), encoding="utf-8", errors="replace").read()[-800:])

print("RESULT: %d/%d passed" % (sum(1 for _, ok in RESULTS if ok), len(RESULTS)))
