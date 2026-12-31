# -*- coding: utf-8 -*-
"""Plume Web: a private window leaves nothing in the normal profile (night audit 2026-12-14, unit web-native).

A copy of the given plume.exe (WebView2Loader.dll next to it) runs on a throwaway LOCALAPPDATA and APPDATA, its debug
port on 127.0.0.1 only, every host name except 127.0.0.1/localhost resolving to nothing. Test pages are served here on
127.0.0.1. The window opens without activation; clicks go through the debug port, never the real mouse. Plume is
closed by WM_CLOSE to its own windows (by process id), killed by process id only if it hangs.

The normal window gets a cookie (normal=1) from the test site. Then, in a private window:
  P1  the title of a private page never lands in the normal history (same address as the last normal visit)
  P2  a peek (Shift+click) opened in a private window does not use the normal profile (no normal cookie sent)
  P3  "Open as a tab" from that peek opens a PRIVATE tab, which sends no normal cookie
  P4  "Reopen closed tab" in a private window opens a PRIVATE tab
  P5  nothing browsed in the private window is in plume.json afterwards (history, session)
and the honest checks: the normal window still sends its cookie, the peek still opens.

Downloads (second pass, 2026-12-15):
  D0  this Plume saves its downloads in the sandbox: PLUME_SETUP_SANDBOX with a LOCALAPPDATA that is not this
      user's makes it use <sandbox>\\local\\Downloads (setup::sandbox_downloads). A build without that folder is
      NOT asked to download anything: its file would land in the real Downloads folder. "Ask where to save" is off
      (dlAsk false, checked before any download): Windows' Save-as dialog is never opened.
  D1  a download made in a private window is listed in that window
  D2  it is not listed in the normal window (the normal window's own download is: honest check)
  D3  once the last private window is closed it is gone: not in the normal window, not in a new private window
  D4  every test file is in the sandbox folder, none in the real Downloads folder (its listing is only read)

    python private_e2e.py <plume.exe> <label>      -> %TEMP%\\plume-night\\web-native-e2e-<label>.txt
"""
import ctypes, http.server, json, os, shutil, subprocess, sys, threading, time
from ctypes import wintypes
import urllib.parse

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import cdpws  # noqa: E402

EXE = os.path.abspath(sys.argv[1])
LABEL = sys.argv[2] if len(sys.argv) > 2 else "run"
CDP, P1 = 48200, 48201
GUARD = os.path.join(os.path.expanduser("~"), ".claude", "plume-notify", "fg.ps1")  # optional: stops the run while a game is in front
# a new folder per run: a WebView2 that is still shutting down can hold the previous run's files for a while
ROOT = os.path.join(os.environ["TEMP"], "plume-night", "web-native-e2e", "%s-%d" % (LABEL, int(time.time())))
os.makedirs(os.path.dirname(ROOT), exist_ok=True)
OUT = open(os.path.join(os.environ["TEMP"], "plume-night", "web-native-e2e-%s.txt" % LABEL), "w", encoding="utf-8")
user32 = ctypes.windll.user32
results = []


def log(*a):
    s = " ".join(str(x) for x in a)
    OUT.write(s + "\n")
    OUT.flush()
    print(s, flush=True)


def check(name, ok, detail=""):
    results.append((name, ok, detail))
    log(("PASS" if ok else "FAIL"), name, "--", detail)


if os.path.exists(GUARD) and subprocess.run(["powershell", "-ExecutionPolicy", "Bypass", "-File", GUARD], capture_output=True).returncode == 1:
    raise SystemExit("a game is running: no window")

# ---------------------------------------------------------------- test pages
HITS = []  # (path, query, cookie header)
LOCK = threading.Lock()


def page(title, body, script=""):
    return ("<!doctype html><html><head><meta charset=utf-8><title>%s</title></head><body style='font:16px sans-serif'>%s"
            "<script>%s</script></body></html>" % (title, body, script)).encode()


PAGES = {
    "/setcookie": page("cookie set", "<h1>cookie set</h1>"),
    # the title says which profile the page sees: the normal one has the cookie, a private one has not
    "/tleak": page("loading", "<h1>title</h1>", "document.title = document.cookie.includes('normal=1') ? 'Normal title' : 'PRIVATE SECRET TITLE';"),
    "/peeklink": page("peeklink", "<a id=a href='http://127.0.0.1:%d/peek-target' style='display:block;width:300px;height:60px'>peek link</a>" % P1),
    "/peek-target": page("peek target", "<h1>peek target</h1>"),
    "/reopen-me": page("reopen me", "<h1>reopen me</h1>"),
}
# the test files, with names no real file has (D4 looks for them in the real Downloads folder)
STAMP = "%d-%d" % (int(time.time()), os.getpid())
DL_NORMAL, DL_PRIVATE = "plume-night-normal-%s.txt" % STAMP, "plume-night-private-%s.txt" % STAMP
DL_NAMES = (DL_NORMAL, DL_PRIVATE)


def real_downloads():
    """This user's real Downloads folder, as Windows knows it (read only: its listing, never written)."""
    class GUID(ctypes.Structure):
        _fields_ = [("a", wintypes.DWORD), ("b", wintypes.WORD), ("c", wintypes.WORD), ("d", ctypes.c_ubyte * 8)]
    g = GUID(0x374DE290, 0x123F, 0x4565, (ctypes.c_ubyte * 8)(0x91, 0x64, 0x39, 0xC4, 0x92, 0x5E, 0x46, 0x7B))
    p = ctypes.c_wchar_p()
    if ctypes.windll.shell32.SHGetKnownFolderPath(ctypes.byref(g), 0, None, ctypes.byref(p)) != 0:
        return None
    s = p.value
    ctypes.windll.ole32.CoTaskMemFree(p)
    return s


class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_GET(self):
        u = urllib.parse.urlparse(self.path)
        with LOCK:
            HITS.append((u.path, u.query, self.headers.get("Cookie", "")))
        body = PAGES.get(u.path) or page("404", "nothing")
        name = urllib.parse.parse_qs(u.query).get("n", [""])[0]
        if u.path == "/file" and name in DL_NAMES:
            body = ("plume test download " + name).encode()
        self.send_response(200)
        if u.path == "/file" and name in DL_NAMES:
            # a file to save, not a page (WebView2's DownloadStarting)
            self.send_header("Content-Type", "application/octet-stream")
            self.send_header("Content-Disposition", 'attachment; filename="%s"' % name)
        else:
            self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        if u.path == "/setcookie":
            self.send_header("Set-Cookie", "normal=1; Max-Age=3600; Path=/")
        self.end_headers()
        self.wfile.write(body)


srv = http.server.ThreadingHTTPServer(("127.0.0.1", P1), H)
srv.daemon_threads = True
threading.Thread(target=srv.serve_forever, daemon=True).start()


def hits(path):
    with LOCK:
        return [h for h in HITS if h[0] == path]


# ---------------------------------------------------------------- sandbox
def stop_leftovers():
    """WebView2 processes still running on THIS sandbox's profile (a previous run that was killed): stopped by id."""
    ps = ("Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -like '*%s*' } | "
          "ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }") % ROOT.replace("'", "''")
    subprocess.run(["powershell", "-NoProfile", "-Command", ps], capture_output=True)


stop_leftovers()
for _ in range(10):
    shutil.rmtree(ROOT, ignore_errors=True)
    if not os.path.exists(ROOT):
        break
    time.sleep(1)
app = os.path.join(ROOT, "app")
os.makedirs(app)
shutil.copy(EXE, os.path.join(app, "plume.exe"))
shutil.copy(os.environ.get("WV2_LOADER") or os.path.join(os.path.dirname(EXE), "WebView2Loader.dll"), app)
data = os.path.join(ROOT, "local", "Plume")
os.makedirs(data)
cfg = {"onboarded": True, "lang": "en", "theme": "dark", "defAsk": False, "restore": True, "mode": "full",
       "peek": True, "peekTrigger": "shift", "updAuto": False, "sleepWl": True, "sleepList": ["127.0.0.1:%d" % P1],
       "dlAsk": False}  # no Save-as dialog: it would open in, and remember, the real Downloads folder
open(os.path.join(data, "plume.json"), "w", encoding="utf-8").write(json.dumps({"cfg": cfg}))
# uBlock Origin Lite (src/ubol.rs) counts as already decided here: otherwise any build would download it from GitHub
os.makedirs(os.path.join(data, "extensions"), exist_ok=True)
open(os.path.join(data, "extensions", "ubol.json"), "w", encoding="utf-8").write('{"done": true, "auto": false}')
SANDBOX_DL = os.path.join(ROOT, "local", "Downloads")  # setup::sandbox_downloads of this Plume
REAL_DL = real_downloads()
rules = "MAP * ~NOTFOUND, EXCLUDE localhost, EXCLUDE 127.0.0.1"
env = dict(os.environ, LOCALAPPDATA=os.path.join(ROOT, "local"), APPDATA=os.path.join(ROOT, "roaming"), PLUME_SETUP_SANDBOX="1",
           PLUME_SUITE_LANG="en", PLUME_UPDATE_FEED="http://127.0.0.1:48239/latest.json",
           WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=%d --remote-debugging-address=127.0.0.1 --disable-renderer-backgrounding --disable-backgrounding-occluded-windows "--host-resolver-rules=%s"' % (CDP, rules))
si = subprocess.STARTUPINFO()
si.dwFlags |= subprocess.STARTF_USESHOWWINDOW
si.wShowWindow = 4  # SW_SHOWNOACTIVATE
proc = subprocess.Popen([os.path.join(app, "plume.exe")], env=env, startupinfo=si, stdout=subprocess.DEVNULL, stderr=open(os.path.join(ROOT, "stderr.txt"), "w"))
log("plume pid", proc.pid, "exe", EXE)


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


def click(sess, sel, modifiers=0):
    r = sess.eval("(()=>{const e=document.querySelector(%s);if(!e)return null;const b=e.getBoundingClientRect();return [b.left+b.width/2,b.top+b.height/2]})()" % json.dumps(sel))
    if not r:
        return False
    sess.call("Input.dispatchMouseEvent", {"type": "mouseMoved", "x": r[0], "y": r[1], "modifiers": modifiers})
    for ty in ("mousePressed", "mouseReleased"):
        sess.call("Input.dispatchMouseEvent", {"type": ty, "x": r[0], "y": r[1], "button": "left", "clickCount": 1, "modifiers": modifiers})
    return True


def url(path):
    return "http://127.0.0.1:%d%s" % (P1, path)


def wait_for(fn, secs=12.0):
    end = time.time() + secs
    while True:
        v = fn()
        if v or time.time() > end:
            return v
        time.sleep(0.5)


def tabs_of(sess):
    return json.loads(sess.eval("JSON.stringify(S.tabs.map(t=>({id:t.id,u:t.u,t:t.t,p:t.p})))") or "[]")


def dls(sess):
    """The downloads list this window's interface holds (what its Downloads panel shows)."""
    r = sess.eval("JSON.stringify(DLS.map(d=>({n:d.name||'',s:d.state||'',p:d.path||'',priv:!!d.priv})))")
    return json.loads(r) if isinstance(r, str) else []


def fresh_dls(sess):
    """Asks Plume for this window's list again (dl-list), waits for its answer, then reads it."""
    sess.eval("if(!window.__dlw){const o=window.D;window.D=(l)=>{window.__dln=(window.__dln||0)+1;o(l)};window.__dlw=1}")
    n0 = sess.eval("window.__dln||0")
    sess.eval("send('dl-list')")
    got = wait_for(lambda: (sess.eval("window.__dln||0") or 0) > n0, 10)
    return dls(sess) if got else [{"n": "(no answer to dl-list)", "s": "", "p": "", "priv": False}]


def ui_targets():
    return set(t["id"] for t in cdpws.targets(CDP) if "plume.ui" in t["url"])


ui = pui = pui2 = None
dl_ok = False
try:
    time.sleep(16)  # debug-port freeze trap: no DevTools call before ~15 s
    ui = cdpws.session(CDP, "plume.ui")
    log("ui state:", ui.eval("typeof S"), ui.eval("S.version"))

    # ---- normal window: a cookie, a closed tab, and the last visit = /tleak
    wait_for(lambda: ui.eval("S.ready !== false && typeof send === 'function'"), 20)
    ui.eval("send('open', {u: %s})" % json.dumps(url("/setcookie")))
    wait_for(lambda: hits("/setcookie"), 20)
    time.sleep(1)

    # ---- D0: downloads are tested only where they land in the sandbox
    ask = ui.eval("S.cfg.dlAsk")
    dl_ok = os.path.isdir(SANDBOX_DL) and ask is False and bool(REAL_DL) and os.path.normcase(SANDBOX_DL) != os.path.normcase(REAL_DL)
    check("D0 this Plume saves test downloads in the sandbox (no Save-as dialog)", dl_ok,
          "sandbox folder %s exists=%s, dlAsk=%r, real Downloads=%s%s" % (SANDBOX_DL, os.path.isdir(SANDBOX_DL), ask, REAL_DL,
                                                                          "" if dl_ok else " -> no download is made by this run"))
    if dl_ok:
        # honest: a download in the normal window, listed there, saved in the sandbox
        ui.eval("send('go', {u: %s})" % json.dumps(url("/file?n=" + DL_NORMAL)))
        d = wait_for(lambda: [x for x in dls(ui) if x["n"] == DL_NORMAL and x["s"] == "done"], 20)
        inside = bool(d) and os.path.normcase(os.path.dirname(d[0]["p"] or "")) == os.path.normcase(SANDBOX_DL)
        check("honest: a download in the normal window is listed there and saved in the sandbox", inside, "normal window list %s" % dls(ui))
        if not inside:
            dl_ok = False  # (and nothing more is downloaded)
    ui.eval("send('open', {u: %s})" % json.dumps(url("/reopen-me")))
    wait_for(lambda: ui.eval("(S.tabs.find(t=>t.id===S.a)||{}).t") == "reopen me", 20)
    ui.eval("send('close', {id: S.a})")
    time.sleep(1)
    ui.eval("send('open', {u: %s})" % json.dumps(url("/tleak")))
    wait_for(lambda: ui.eval("(S.tabs.find(t=>t.id===S.a)||{}).t") == "Normal title", 20)
    time.sleep(1)
    wait_for(lambda: hits("/tleak"), 10)
    normal_cookie = [h[2] for h in hits("/tleak")]
    check("honest: the normal window sends its cookie", any("normal=1" in c for c in normal_cookie), "cookies seen by /tleak: %s" % normal_cookie)
    log("normal tabs:", tabs_of(ui))

    # ---- private window
    first = set(t["id"] for t in cdpws.targets(CDP) if "plume.ui" in t["url"])
    ui.eval("send('private')")
    pv = wait_for(lambda: [t for t in cdpws.targets(CDP) if "plume.ui" in t["url"] and t["id"] not in first], 20)
    if not pv:
        check("private window opened", False, "no second interface")
        raise SystemExit
    pui = cdpws.Session(pv[0]["webSocketDebuggerUrl"])
    wait_for(lambda: pui.eval("typeof S === 'object' && Array.isArray(S.tabs) && S.tabs.length > 0"), 20)
    log("private window tabs:", tabs_of(pui))

    # P1: same address as the last normal visit, another title
    n0 = len(hits("/tleak"))
    pui.eval("send('go', {u: %s})" % json.dumps(url("/tleak")))
    wait_for(lambda: pui.eval("(S.tabs.find(t=>t.id===S.a)||{}).t") == "PRIVATE SECRET TITLE", 20)
    time.sleep(1)
    priv_cookie = [h[2] for h in hits("/tleak")[n0:]]
    log("private /tleak cookies:", priv_cookie, "tabs:", tabs_of(pui))
    hist = ui.eval("JSON.stringify((window.HIST||[]).slice(0,3))")
    log("normal window history head (UI copy, may be stale):", hist)

    # P2: peek by Shift+click in the private window
    pui.eval("send('go', {u: %s})" % json.dumps(url("/peeklink")))
    wait_for(lambda: pui.eval("(S.tabs.find(t=>t.id===S.a)||{}).t") == "peeklink", 20)
    pg = cdpws.session(CDP, "/peeklink")
    n0 = len(hits("/peek-target"))
    click(pg, "#a", modifiers=8)  # Shift+click
    pk = wait_for(lambda: pui.eval("PEEK.url || ''"))
    time.sleep(1)
    pg.close()
    peek_hits = hits("/peek-target")[n0:]
    check("honest: Shift+click opens a peek in the private window", bool(pk) and "peek-target" in pk, "peek=%r, hits %d" % (pk, len(peek_hits)))
    check("P2 a peek in a private window does not send the normal profile's cookie",
          bool(peek_hits) and not any("normal=1" in h[2] for h in peek_hits), "cookies sent by the peek: %s" % [h[2] for h in peek_hits])

    # P3: open the peek as a tab
    n0 = len(hits("/peek-target"))
    pui.eval("send('peek-tab')")
    wait_for(lambda: [x for x in tabs_of(pui) if "peek-target" in (x["u"] or "")] and hits("/peek-target")[n0:])
    t = tabs_of(pui)
    pt = [x for x in t if "peek-target" in (x["u"] or "")]
    tab_hits = hits("/peek-target")[n0:]
    check("P3 'open as a tab' from a private peek opens a private tab", bool(pt) and all(x["p"] for x in pt), "tabs %s" % t)
    check("P3 that tab does not send the normal profile's cookie", bool(tab_hits) and not any("normal=1" in h[2] for h in tab_hits), "cookies: %s" % [h[2] for h in tab_hits])

    # P4: reopen closed tab in the private window
    n0 = len(hits("/reopen-me"))
    pui.eval("send('reopen')")
    wait_for(lambda: [x for x in tabs_of(pui) if "reopen-me" in (x["u"] or "")] and hits("/reopen-me")[n0:])
    t = tabs_of(pui)
    rt = [x for x in t if "reopen-me" in (x["u"] or "")]
    re_hits = hits("/reopen-me")[n0:]
    check("P4 'reopen closed tab' in a private window opens a private tab", bool(rt) and all(x["p"] for x in rt), "tabs %s" % t)
    check("P4 that tab does not send the normal profile's cookie", bool(re_hits) and not any("normal=1" in h[2] for h in re_hits), "cookies: %s" % [h[2] for h in re_hits])

    # ---- D1..D3: a download made in the private window
    if dl_ok:
        pui.eval("send('go', {u: %s})" % json.dumps(url("/file?n=" + DL_PRIVATE)))
        d = wait_for(lambda: [x for x in dls(pui) if x["n"] == DL_PRIVATE and x["s"] == "done"], 20)
        check("D1 a download made in a private window is listed in that window", bool(d), "private window list %s" % dls(pui))
        nl = fresh_dls(ui)
        check("D2 it is not listed in the normal window", not any(x["n"] == DL_PRIVATE for x in nl), "normal window list %s" % nl)
        check("honest: the normal window still lists its own download", any(x["n"] == DL_NORMAL for x in nl), "normal window list %s" % nl)
        # the last private window closes (its own "close window")
        before_close = ui_targets()
        pui.eval("send('quit')")
        gone = wait_for(lambda: len(ui_targets()) < len(before_close), 20)
        pui.close()
        pui = None
        nl = fresh_dls(ui)
        check("D3 once the last private window is closed, its download is gone from the normal window", bool(gone) and not any(x["n"] == DL_PRIVATE for x in nl),
              "private window closed=%s, normal window list %s" % (bool(gone), nl))
        first = ui_targets()
        ui.eval("send('private')")
        pv2 = wait_for(lambda: [t for t in cdpws.targets(CDP) if "plume.ui" in t["url"] and t["id"] not in first], 20)
        if pv2:
            pui2 = cdpws.Session(pv2[0]["webSocketDebuggerUrl"])
            wait_for(lambda: pui2.eval("typeof S === 'object' && Array.isArray(S.tabs) && S.tabs.length > 0 && typeof send === 'function'"), 20)
            pl = fresh_dls(pui2)
        else:
            pl = [{"n": "(no new private window)"}]
        check("D3 ... and from a new private window", bool(pv2) and not any(x["n"] == DL_PRIVATE for x in pl), "new private window list %s" % pl)

    # P5 below: what the private window browsed must be in neither the history nor the session of plume.json
finally:
    # close every window of this Plume (the session and history are written on exit): the interface's own
    # "close window" first, then WM_CLOSE to what is left
    for s in (pui2, pui, ui):
        try:
            if s:
                s.eval("send('quit')", timeout=5)
                time.sleep(2)
        except Exception as e:
            log("quit:", e)
    try:
        proc.wait(10)
    except subprocess.TimeoutExpired:
        pass
    for h in windows_of(proc.pid):
        user32.PostMessageW(h, 0x0010, 0, 0)
    try:
        proc.wait(30)
    except subprocess.TimeoutExpired:
        for h in windows_of(proc.pid):
            user32.PostMessageW(h, 0x0010, 0, 0)
        try:
            proc.wait(20)
        except subprocess.TimeoutExpired:
            log("killing pid", proc.pid, "and its WebView2 processes")
            subprocess.run(["taskkill", "/PID", str(proc.pid), "/T", "/F"], capture_output=True)
    for s in (ui, pui, pui2):
        if s:
            s.close()

saved = {}
try:
    saved = json.load(open(os.path.join(data, "plume.json"), encoding="utf-8"))
except Exception as e:
    log("plume.json unreadable:", e)
hist = saved.get("history", [])
tl = [h for h in hist if "/tleak" in h.get("u", "")]
check("P1 a private page's title does not replace the normal history's title", bool(tl) and all(h.get("t") == "Normal title" for h in tl), "history /tleak: %s" % tl)
text = json.dumps({"history": hist, "session": saved.get("session"), "windows": saved.get("windows")})
check("P5 nothing browsed in the private window is in plume.json", "peek-target" not in text and "PRIVATE SECRET" not in text,
      "history %s / session %s / windows %s" % ([h.get("u") for h in hist], saved.get("session"), saved.get("windows")))
# the closed normal tab /reopen-me must not come back as part of a normal session either
sess_urls = [x.get("u") for x in (saved.get("session") or [])] + [x.get("u") for w in (saved.get("windows") or []) for x in w.get("session", [])]
check("P5 the tab reopened in the private window is not saved in the session", not any("reopen-me" in (u or "") for u in sess_urls), "session urls %s" % sess_urls)

# D4: where the test files are (the real Downloads folder is only listed)
if dl_ok:
    in_box = sorted(n for n in DL_NAMES if os.path.isfile(os.path.join(SANDBOX_DL, n)))
    stray = sorted(n for n in os.listdir(REAL_DL) if n.startswith("plume-night-") and STAMP in n) if REAL_DL and os.path.isdir(REAL_DL) else []
    check("D4 both test files are in the sandbox folder, none in the real Downloads folder", in_box == sorted(DL_NAMES) and not stray,
          "sandbox %s: %s; real Downloads: %s" % (SANDBOX_DL, in_box, stray or "none of them"))
    if stray:
        log("WARNING: test file(s) in the real Downloads folder (left untouched for the report):", stray)

log("all hits:", [(h[0], h[2]) for h in HITS])
time.sleep(2)
stop_leftovers()
n_ok = sum(1 for r in results if r[1])
log("RESULT %d/%d passed" % (n_ok, len(results)))
OUT.close()
srv.shutdown()
