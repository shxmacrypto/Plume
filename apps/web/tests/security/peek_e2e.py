# -*- coding: utf-8 -*-
"""Plume Web: the link peek has a tab's protections (ad blocker, focus mode, Plume's downloads).
A copy of the given plume.exe (WebView2Loader.dll next to it) runs on a throwaway LOCALAPPDATA and APPDATA (and
PLUME_SETUP_SANDBOX: downloads land in the sandbox), its debug port on 127.0.0.1 only. Host names resolve to nothing
except 127.0.0.1, localhost, one domain of Plume's ad list and focus.test, both mapped to 127.0.0.1 (--host-resolver-rules):
nothing leaves the machine. Pages are served here. The window opens without activation; clicks go through the debug port.
Plume is closed by WM_CLOSE to its own windows (by process id), killed by process id only if it hangs.
  K1  a page shown in the peek does not load a resource from an ad domain (honest: the same page in a tab neither)
  K2  during a focus session a blocked site is not shown in the peek (Plume's page is)
  K3  a file downloaded from the peek is in Plume's downloads list, saved in the sandbox
    python peek_e2e.py <plume.exe> [label]      -> %TEMP%\\plume-peek-e2e\\<label>\\result.txt
"""
import ctypes, http.server, json, os, shutil, subprocess, sys, threading, time, urllib.parse
from ctypes import wintypes
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import cdpws  # noqa: E402

EXE = os.path.abspath(sys.argv[1])
LABEL = sys.argv[2] if len(sys.argv) > 2 else "run"
CDP, P1 = 48220, 48221
ROOT = os.path.join(os.environ["TEMP"], "plume-peek-e2e", "%s-%d" % (LABEL, int(time.time())))
os.makedirs(ROOT)
OUT = open(os.path.join(ROOT, "result.txt"), "w", encoding="utf-8")
user32 = ctypes.windll.user32
results = []
AD = next(l.strip() for l in open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "assets", "adlist.txt"), encoding="utf-8")
          if l.strip() and not l.startswith("#"))
DL = "plume-peek-%d.txt" % os.getpid()


def log(*a):
    s = " ".join(str(x) for x in a)
    OUT.write(s + "\n")
    OUT.flush()
    print(s, flush=True)


def check(name, ok, detail=""):
    results.append((name, ok))
    log(("PASS" if ok else "FAIL"), name, "--", detail)


def page(title, body):
    return ("<!doctype html><html><head><meta charset=utf-8><title>%s</title></head><body>%s</body></html>" % (title, body)).encode()


def link(i, href):
    return "<a id=%s href='%s' style='display:block;width:300px;height:40px'>%s</a>" % (i, href, i)


PAGES = {
    "/links": page("links", link("ad", "http://127.0.0.1:%d/adpage" % P1) + link("focus", "http://focus.test:%d/blocked" % P1)
                   + link("dl", "http://127.0.0.1:%d/file" % P1)),
    "/adpage": page("adpage", "<img src='http://%s:%d/adhit.png'>" % (AD, P1)),
    "/blocked": page("blocked", "<h1>blocked site</h1>"),
}
HITS = []
LOCK = threading.Lock()


class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_GET(self):
        u = urllib.parse.urlparse(self.path)
        with LOCK:
            HITS.append(u.path)
        if u.path == "/file":
            body = b"plume peek download"
            self.send_response(200)
            self.send_header("Content-Type", "application/octet-stream")
            self.send_header("Content-Disposition", 'attachment; filename="%s"' % DL)
        else:
            body = PAGES.get(u.path) or page("404", "nothing")
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)


srv = http.server.ThreadingHTTPServer(("127.0.0.1", P1), H)
srv.daemon_threads = True
threading.Thread(target=srv.serve_forever, daemon=True).start()


def hits(path):
    with LOCK:
        return HITS.count(path)


app = os.path.join(ROOT, "app")
os.makedirs(app)
shutil.copy(EXE, os.path.join(app, "plume.exe"))
shutil.copy(os.environ.get("WV2_LOADER") or os.path.join(os.path.dirname(EXE), "WebView2Loader.dll"), app)
data = os.path.join(ROOT, "local", "Plume")
os.makedirs(os.path.join(data, "extensions"))
cfg = {"onboarded": True, "lang": "en", "defAsk": False, "mode": "full", "peek": True, "peekTrigger": "shift", "dlAsk": False,
       "ab": True, "focus": True, "focusSites": ["focus.test"], "updates": False}
open(os.path.join(data, "plume.json"), "w", encoding="utf-8").write(json.dumps({"cfg": cfg}))
open(os.path.join(data, "extensions", "ubol.json"), "w", encoding="utf-8").write('{"done": true, "auto": false}')
SANDBOX_DL = os.path.join(ROOT, "local", "Downloads")
rules = "MAP %s 127.0.0.1, MAP focus.test 127.0.0.1, MAP * ~NOTFOUND, EXCLUDE localhost, EXCLUDE 127.0.0.1" % AD
env = dict(os.environ, LOCALAPPDATA=os.path.join(ROOT, "local"), APPDATA=os.path.join(ROOT, "roaming"), PLUME_SETUP_SANDBOX="1",
           PLUME_SUITE_LANG="en", PLUME_UPDATE_FEED="http://127.0.0.1:%d/latest.json" % P1,
           WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=%d --remote-debugging-address=127.0.0.1 --disable-renderer-backgrounding --disable-backgrounding-occluded-windows "--host-resolver-rules=%s"' % (CDP, rules))
si = subprocess.STARTUPINFO()
si.dwFlags |= subprocess.STARTF_USESHOWWINDOW
si.wShowWindow = 4  # SW_SHOWNOACTIVATE
proc = subprocess.Popen([os.path.join(app, "plume.exe")], env=env, startupinfo=si, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
log("plume pid", proc.pid, "ad domain", AD)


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


def wait_for(fn, secs=12.0):
    end = time.time() + secs
    while True:
        v = fn()
        if v or time.time() > end:
            return v
        time.sleep(0.5)


def shift_click(sess, sel):
    r = sess.eval("(()=>{const e=document.querySelector(%s);const b=e.getBoundingClientRect();return [b.left+b.width/2,b.top+b.height/2]})()" % json.dumps(sel))
    sess.call("Input.dispatchMouseEvent", {"type": "mouseMoved", "x": r[0], "y": r[1], "modifiers": 8})
    for ty in ("mousePressed", "mouseReleased"):
        sess.call("Input.dispatchMouseEvent", {"type": ty, "x": r[0], "y": r[1], "button": "left", "clickCount": 1, "modifiers": 8})


def url(p):
    return "http://127.0.0.1:%d%s" % (P1, p)


ui = None
try:
    time.sleep(16)  # no DevTools call before ~15 s (debug-port trap)
    ui = cdpws.session(CDP, "plume.ui")
    wait_for(lambda: ui.eval("typeof send === 'function' && Array.isArray(S.tabs) && S.tabs.length > 0"), 20)
    # honest: in a tab the ad resource is blocked
    ui.eval("send('go', {u: %s})" % json.dumps(url("/adpage")))
    wait_for(lambda: hits("/adpage"), 20)
    time.sleep(3)
    check("honest: a tab does not load the ad resource", hits("/adhit.png") == 0, "ad hits %d" % hits("/adhit.png"))
    ui.eval("send('go', {u: %s})" % json.dumps(url("/links")))
    wait_for(lambda: ui.eval("(S.tabs.find(t=>t.id===S.a)||{}).t") == "links", 20)
    pg = cdpws.session(CDP, "/links")
    # K1
    shift_click(pg, "#ad")
    opened = wait_for(lambda: hits("/adpage") >= 2, 15)
    time.sleep(3)
    check("honest: Shift+click opens the peek", bool(opened), "adpage hits %d" % hits("/adpage"))
    check("K1 the peek does not load a resource from an ad domain", hits("/adhit.png") == 0, "ad hits %d" % hits("/adhit.png"))
    ui.eval("send('peek-close')")
    time.sleep(1)
    # K2
    ui.eval("send('focus-start')")
    time.sleep(1)
    check("honest: the focus session runs", (ui.eval("S.focus && S.focus.phase") or "") == "focus", str(ui.eval("JSON.stringify(S.focus)")))
    shift_click(pg, "#focus")
    time.sleep(5)
    # the engine may already have asked the server for the page when Plume cancels the navigation (a tab does the same):
    # what counts is that the page is not shown, Plume's own page is
    shown = [t.get("url") for t in cdpws.targets(CDP) if t.get("type") == "page"]
    text = cdpws.session(CDP, "about:blank").eval("document.body.innerText") if "about:blank" in shown else ""
    check("K2 a site blocked by the focus session is not shown in the peek, Plume's page is",
          not any("focus.test" in (u or "") for u in shown) and "is paused during your focus session" in text, "%s | %s" % (shown, text.replace("\n", " ")[:120]))
    ui.eval("send('focus-stop')")
    ui.eval("send('peek-close')")
    time.sleep(1)
    # K3
    shift_click(pg, "#dl")
    d = wait_for(lambda: json.loads(ui.eval("JSON.stringify(DLS.filter(d=>d.name===%s&&d.state==='done').map(d=>d.path))" % json.dumps(DL)) or "[]"), 20)
    inside = bool(d) and os.path.normcase(os.path.dirname(d[0])) == os.path.normcase(SANDBOX_DL)
    check("K3 a download from the peek is in Plume's list and saved in the sandbox", inside, "list paths %s" % d)
    pg.close()
finally:
    try:
        if ui:
            ui.eval("send('quit')", timeout=5)
    except Exception as e:
        log("quit:", e)
    try:
        proc.wait(15)
    except subprocess.TimeoutExpired:
        for h in windows_of(proc.pid):
            user32.PostMessageW(h, 0x0010, 0, 0)
        try:
            proc.wait(20)
        except subprocess.TimeoutExpired:
            subprocess.run(["taskkill", "/PID", str(proc.pid), "/T", "/F"], capture_output=True)
    if ui:
        ui.close()

log("RESULT %d/%d passed" % (sum(1 for r in results if r[1]), len(results)))
OUT.close()
srv.shutdown()
