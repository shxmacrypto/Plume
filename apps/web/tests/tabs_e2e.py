# -*- coding: utf-8 -*-
"""Plume Web: tabs, spaces, containers, sessions, notes, history and favorites keep what belongs to the person. The real window, on a
copy of the given plume.exe (WebView2Loader.dll next to it) and a throwaway profile for each part, debug port and pages on 127.0.0.1
only, every other host resolves to nothing. Only the processes started here are ended.
  K  the last normal window closed before an InPrivate one: its tabs come back at the next start
  S  leaving a space: which pages stay open, and what a page does while its space is not shown
  V  one page on screen after Duplicate, Close others, Close tabs to the right
  U  the Ultra-light mode shows the tabs of every space
  C  containers: a new number each time, kept by Duplicate, Reopen, the archive, sessions and the reset of the settings
  P  sessions and groups saved from an InPrivate window
  N  a note stays with the site it was opened for
  H  history of pages that change address without a new document
  X  opened again while the history is being cleared at exit
  B  favorites separate for each space
  M  memory readings of many pages with frames, <seconds> long (not in the default list): M=1800
    python tabs_e2e.py <plume.exe> [letters]      -> %TEMP%\\plume-tabs-e2e\\<time>\\result.txt
"""
import ctypes, http.server, json, os, shutil, subprocess, sys, threading, time, urllib.parse
from ctypes import wintypes
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "security"))
import cdpws  # noqa: E402

EXE = os.path.abspath(sys.argv[1])
PARTS = sys.argv[2] if len(sys.argv) > 2 else "KSVUCPNHXB"
CDP, P1 = 48280, 48281
ROOT = os.path.join(os.environ["TEMP"], "plume-tabs-e2e", str(int(time.time())))
os.makedirs(ROOT)
OUT = open(os.path.join(ROOT, "result.txt"), "w", encoding="utf-8")
user32 = ctypes.windll.user32
results = []


def log(*a):
    s = " ".join(str(x) for x in a)
    OUT.write(s + "\n")
    OUT.flush()
    print(s.encode("ascii", "replace").decode(), flush=True)


def check(name, ok, detail=""):
    results.append((name, bool(ok)))
    log(("PASS" if ok else "FAIL"), name, "--", detail)


def wait_for(fn, secs=12.0):
    end = time.time() + secs
    while True:
        try:
            v = fn()
        except Exception:
            v = None
        if v or time.time() > end:
            return v
        time.sleep(0.4)


# ---------- what is served: /<anything>, its title is its path ----------
BODY = {
    "/form": "<form><input id=i style='display:block;width:300px;height:40px'></form><a id=next href='/after'>next</a>",
    "/app": "<button id=b style='width:200px;height:40px'>go</button><script>let n=0;b.onclick=()=>{n++;history.pushState({},'','/step'+n);document.title='step'+n}</script>",
    "/frames": "".join("<iframe src='/f%d' width=60 height=40></iframe>" % i for i in range(20)),
}


HITS = []  # paths asked for, in order


class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_GET(self):
        u = urllib.parse.urlparse(self.path)
        HITS.append(u.path)
        if u.path.endswith(".svg"):
            body = b"<svg xmlns='http://www.w3.org/2000/svg' width='400' height='300'><rect width='400' height='300' fill='#f0f'/></svg>"
            self.send_response(200)
            self.send_header("Content-Type", "image/svg+xml")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            return self.wfile.write(body)
        body = ("<!doctype html><meta charset=utf-8><title>%s</title><h1>%s</h1>%s" % (u.path[1:], u.path[1:], BODY.get(u.path, ""))).encode()
        self.send_response(200)
        for k, v in [("Content-Type", "text/html"), ("Content-Length", str(len(body))), ("Cache-Control", "no-store")]:
            self.send_header(k, v)
        self.end_headers()
        self.wfile.write(body)


class Server(http.server.ThreadingHTTPServer):
    daemon_threads = True
    request_queue_size = 256

    def handle_error(self, *a):
        pass


srv = Server(("127.0.0.1", P1), H)
threading.Thread(target=srv.serve_forever, daemon=True).start()


def url(p, host="127.0.0.1"):
    return "http://%s:%d%s" % (host, P1, p)


def path_of(u):
    return urllib.parse.urlparse(u).path


def windows_of(pid):
    found = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def each(h, _):
        p, c = wintypes.DWORD(), ctypes.create_unicode_buffer(64)
        user32.GetWindowThreadProcessId(h, ctypes.byref(p))
        user32.GetClassNameW(h, c, 64)
        if p.value == pid and user32.IsWindowVisible(h) and c.value != "Tao Thread Event Target":
            found.append(h)
        return True

    user32.EnumWindows(each, 0)
    return found


CFG = {"onboarded": True, "lang": "en", "defAsk": False, "mode": "full", "dlAsk": False, "updates": False, "hibp": False}


class Ui:
    """The interface of one window."""

    def __init__(self, target):
        self.id, self.s = target["id"], cdpws.Session(target["webSocketDebuggerUrl"])
        assert wait_for(lambda: self.js("typeof send === 'function' && Array.isArray(S.tabs) && S.tabs.length > 0") is True, 60), "no interface"

    def js(self, s):
        return self.s.eval(s)

    def send(self, c, **v):
        self.js("send(%s, %s)" % (json.dumps(c), json.dumps(v)))
        time.sleep(1)

    def tabs(self):
        return json.loads(self.js("JSON.stringify(S.tabs)"))

    def paths(self):
        return [path_of(t["u"]) for t in self.tabs()]

    def tab(self, path):
        return next((t for t in self.tabs() if path_of(t["u"]) == path), None)

    def go(self, u):
        self.js("send('go', {u: %s})" % json.dumps(u))
        assert wait_for(lambda: self.js("(S.tabs.find(t=>t.id===S.a)||{}).t") == path_of(u)[1:], 90), "%s never came" % u
        time.sleep(1)

    def new(self, u, cont=0):
        self.send("cont-new", cn=cont) if cont else self.send("new")
        self.go(u)
        return self.js("S.a")


class Plume(Ui):
    """One throwaway profile; `start` may be called again on it."""

    def __init__(self, name, files=None, **cfg):
        state = dict((files or {}).pop("plume.json", {}), cfg=dict(CFG, **cfg))
        self.root = os.path.join(ROOT, name)
        self.app, self.data = os.path.join(self.root, "app"), os.path.join(self.root, "local", "Plume")
        os.makedirs(self.app)
        os.makedirs(os.path.join(self.data, "extensions"))
        shutil.copy(EXE, os.path.join(self.app, "plume.exe"))
        shutil.copy(os.environ.get("WV2_LOADER") or os.path.join(os.path.dirname(EXE), "WebView2Loader.dll"), self.app)
        self.write("plume.json", state)
        self.write(os.path.join("extensions", "ubol.json"), {"done": True, "auto": False})
        for k, v in (files or {}).items():
            self.write(k, v)

    def path(self, name):
        return os.path.join(self.data, name)

    def write(self, name, v):
        with open(self.path(name), "w", encoding="utf-8") as f:
            f.write(json.dumps(v))

    def read(self, name):
        with open(self.path(name), encoding="utf-8") as f:
            return json.load(f)

    def launch(self):
        env = dict(os.environ, LOCALAPPDATA=os.path.join(self.root, "local"), APPDATA=os.path.join(self.root, "roaming"), PLUME_SETUP_SANDBOX="1",
                   PLUME_SUITE_LANG="en", PLUME_UPDATE_FEED=url("/latest.json"),
                   WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=%d --remote-debugging-address=127.0.0.1 --disable-renderer-backgrounding --disable-backgrounding-occluded-windows '
                   '"--host-resolver-rules=MAP *.site.example 127.0.0.1, MAP * ~NOTFOUND, EXCLUDE localhost, EXCLUDE 127.0.0.1"' % CDP)
        si = subprocess.STARTUPINFO()
        si.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        si.wShowWindow = 4  # SW_SHOWNOACTIVATE
        self.proc = subprocess.Popen([os.path.join(self.app, "plume.exe")], env=env, startupinfo=si, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        log("  plume pid", self.proc.pid)

    def start(self):
        self.launch()
        time.sleep(16)  # no DevTools call before ~15 s (debug-port trap)
        wait_for(self.uis, 150)
        Ui.__init__(self, self.uis()[0])
        return self

    @staticmethod
    def uis():
        return [t for t in cdpws.targets(CDP) if "plume.ui" in t["url"]]

    def window(self, c="private", by=None):
        had = [t["id"] for t in self.uis()]
        (by or self).js("send('%s')" % c)
        t = wait_for(lambda: [t for t in self.uis() if t["id"] not in had], 20)
        time.sleep(1)
        return Ui(t[0])

    def ended(self, secs=30):
        try:
            self.proc.wait(secs)
            time.sleep(3)  # WebView2's own processes end after Plume
            return True
        except subprocess.TimeoutExpired:
            return False

    def quit(self, ui=None):
        try:
            (ui or self).s.eval("send('quit')", timeout=5)
        except Exception:
            pass
        if not self.ended(20):
            for h in windows_of(self.proc.pid):
                user32.PostMessageW(h, 0x0010, 0, 0)
            if not self.ended(20):
                subprocess.run(["taskkill", "/PID", str(self.proc.pid), "/T", "/F"], capture_output=True, creationflags=0x08000000)
                time.sleep(3)


def pages():
    return [t for t in cdpws.targets(CDP) if t["url"].startswith("http://127.0.0.1:%d/" % P1) or ".site.example" in t["url"]]


def open_page(path):
    return any(path_of(t["url"]) == path for t in pages() if t["type"] != "iframe")


def on_page(part, js):
    s = cdpws.session(CDP, part)
    try:
        return s.eval(js)
    finally:
        s.close()


def shown():
    """The paths of the pages on screen."""
    out = []
    for t in pages():
        s = cdpws.Session(t["webSocketDebuggerUrl"])
        if s.eval("document.visibilityState") == "visible":
            out.append(path_of(t["url"]))
        s.close()
    return sorted(out)


def click(path, sel, text=""):
    s = cdpws.session(CDP, path)
    r = s.eval("(()=>{const b=document.querySelector(%s).getBoundingClientRect();return [b.left+b.width/2,b.top+b.height/2]})()" % json.dumps(sel))
    for ty in ("mousePressed", "mouseReleased"):
        s.call("Input.dispatchMouseEvent", {"type": ty, "x": r[0], "y": r[1], "button": "left", "clickCount": 1})
    if text:
        s.call("Input.insertText", {"text": text})
    s.close()
    time.sleep(1)


# ---------- K ----------
def part_k():
    p = Plume("keep", {"plume.json": {"spaces": [{"id": 1, "name": "Two", "color": "red", "icon": "home"}], "groups": [{"id": 4, "name": "G", "color": "blue"}],
                                      "session": [{"u": url("/one"), "t": "one", "pin": True}, {"u": url("/two"), "t": "two", "g": 4, "c": 1}, {"u": url("/three"), "t": "three", "sp": 1}],
                                      "active": 1, "space": 0}}, contList=[{"id": 1, "name": "Work", "color": "blue"}]).start()
    pv = p.window()
    pv.go(url("/secret"))
    p.send("quit")
    time.sleep(2)
    check("K0 honest: the normal window is closed, the other one stays", p.proc.poll() is None and len(p.uis()) == 1)
    time.sleep(5)
    pv.go(url("/secret2"))
    p.quit(pv)
    d = p.read("plume.json")
    got = [(path_of(t["u"]), t.get("pin"), t.get("sp"), t.get("c"), t.get("g")) for t in d["session"]]
    check("K1 its tabs are in the saved session", got == [("/one", True, 0, 0, 0), ("/two", False, 0, 1, 4), ("/three", False, 1, 0, 0)], got)
    check("K2 their group too, and nothing of the InPrivate window", [g["id"] for g in d["groups"]] == [4] and "secret" not in json.dumps(d), d["groups"])
    ss = p.read("sessions.json") if os.path.exists(p.path("sessions.json")) else []
    last = [path_of(t["u"]) for s in ss if s.get("auto") for t in s["tabs"]]
    check("K3 the last session holds them", last == ["/one", "/two", "/three"], last)
    p.start()
    check("K4 they are back", p.paths() == ["/one", "/two"] and p.js("S.space") == 0, p.paths())
    # a normal window opened since, with a page of its own, is the session
    pv = p.window()
    p.send("quit")
    n = p.window("window", by=pv)
    n.go(url("/fresh"))
    time.sleep(6)
    n.send("close", id=n.js("S.a"))
    time.sleep(2)
    p.quit(pv)
    got = [path_of(t["u"]) for t in p.read("plume.json")["session"]]
    check("K5 forgotten once another normal window had a page", got == [], got)


# ---------- S ----------
SPACES = {"spaces": [{"id": 1, "name": "Two", "color": "red", "icon": "home"}]}


def part_s():
    p = Plume("spaces", {"plume.json": dict(SPACES)}, restore=False).start()
    p.go(url("/plain"))
    form = p.new(url("/form"))
    click("/form", "#i", "hello")
    p.new(url("/left"))
    p.new(url("/last"))
    p.send("space", sp=1)
    check("S0 honest: a page with nothing in it is unloaded", not open_page("/plain") and not open_page("/last"), [t["url"] for t in pages()])
    check("S1 a page with text in a form stays", open_page("/form") and on_page("/form", "i.value") == "hello")
    check("S2 hidden", "/form" not in shown(), shown())
    # the page goes elsewhere by itself meanwhile
    if open_page("/form"):
        on_page("/form", "setTimeout(()=>{location.href='/moved'},100);1")
        time.sleep(3)
    check("S3 the space on screen did not change", p.js("S.space") == 1, p.js("S.space"))
    p.send("space", sp=0)
    t = next(t for t in p.tabs() if t["id"] == form)
    check("S4 the bar knows where that page went", (path_of(t["u"]), t["t"], t["l"]) == ("/moved", "moved", False), t)
    hist = json.loads(p.js("JSON.stringify(H.map(h=>[h.u,h.t]))"))
    check("S5 and so does the history", [url("/moved"), "moved"] in hist, hist[:4])
    # the new document has no text typed in it
    p.send("space", sp=1)
    check("S6 the next page of that tab is an ordinary one: unloaded", not open_page("/moved"))
    p.send("space", sp=0)
    p.go(url("/form"))
    click("/form", "#i", "again")
    click("/form", "#next")
    wait_for(lambda: open_page("/after"))
    time.sleep(1)
    a = p.js("S.a")
    p.send("act", id=next(t["id"] for t in p.tabs() if t["id"] != a))
    p.send("tab-space", id=a, sp=1)
    check("S7 a tab sent to another space after its form was left: unloaded", not open_page("/after"))
    b = p.new(url("/form"))
    click("/form", "#i", "kept")
    p.send("tab-space", id=b, sp=1)
    check("S8 sent there with text in a form: kept", open_page("/form") and on_page("/form", "i.value") == "kept")
    pv = p.window()
    pv.go(url("/secret"))
    pv.send("space", sp=1)
    check("S9 an InPrivate page stays (nothing could find it again)", open_page("/secret"))
    pv.send("quit")
    p.quit()


# ---------- V ----------
def part_v():
    p = Plume("visible", restore=False).start()
    c = p.js("S.a")
    p.go(url("/cc"))
    b = p.new(url("/bb"))
    a = p.new(url("/aa"))  # its page is the newest: over the others while it is shown
    check("V0 honest: one page on screen", shown() == ["/aa"], shown())
    p.send("dup", id=c)
    time.sleep(2)
    check("V1 a background tab duplicated: only the copy", shown() == ["/cc"] and p.js("S.a") not in (a, b, c), shown())
    check("V2 next to it", [path_of(t["u"]) for t in p.tabs()] == ["/cc", "/cc", "/bb", "/aa"], p.paths())
    p.send("act", id=b)
    check("V3 then another one chosen: only that one", shown() == ["/bb"], shown())
    p.send("act", id=a)
    p.send("pin", id=a)
    p.send("close-others", id=b)
    check("V4 close others, the shown one being pinned", shown() == ["/bb"] and p.paths() == ["/aa", "/bb"], (shown(), p.paths()))
    d = p.new(url("/dd"))
    p.new(url("/ee"))
    p.send("act", id=a)
    p.send("close-right", id=b)
    check("V5 close to the right of a background tab", shown() == ["/bb"] and p.paths() == ["/aa", "/bb"], (shown(), p.paths()))
    # split screen
    e = p.new(url("/ff"))
    p.send("split-with", id=a)
    check("V6 honest: two pages in split screen", shown() == ["/aa", "/ff"], shown())
    p.send("dup", id=b)
    time.sleep(2)
    check("V7 duplicated from split screen: one page", shown() == ["/bb"], shown())
    p.send("act", id=e)
    p.send("split-with", id=a)
    p.send("close-others", id=e)
    check("V8 close others with a pinned half: split screen stays", shown() == ["/aa", "/ff"], shown())
    assert d
    p.quit()


# ---------- U ----------
def part_u():
    p = Plume("ultra", {"plume.json": dict(SPACES, session=[{"u": url("/one"), "t": "one", "sp": 0}, {"u": url("/two"), "t": "two", "sp": 1},
                                                            {"u": url("/three"), "t": "three", "sp": 1, "pin": True}], active=0, space=0)}, split=True).start()
    w = p.window("window")
    w.go(url("/other"))
    check("U0 honest: one tab in this space", p.paths() == ["/one"], p.paths())
    w.send("mode", mode="ultra")
    check("U1 every tab shows, the pinned one first, in the other window too", p.paths() == ["/three", "/one", "/two"], p.paths())
    w.send("mode", mode="full")
    check("U2 back to Full: they are in Main", p.paths() == ["/three", "/one", "/two"] and p.js("S.space") == 0, p.paths())
    w.send("quit")
    p.quit()


# ---------- C ----------
def part_c():
    conts = [{"id": 1, "name": "Work", "color": "blue"}, {"id": 2, "name": "Home", "color": "red"}]
    p = Plume("conts", {"plume.json": dict(session=[{"u": url("/idle"), "t": "idle", "c": 2, "lv": 1}, {"u": url("/start"), "t": "start"}], active=1,
                                           spaces=[{"id": 1, "name": "Two", "color": "red", "icon": "home", "cont": 3}]),
                        "archive.json": [{"u": url("/old"), "t": "old", "closed": int(time.time() * 1000), "c": 2}, {"u": url("/gone"), "t": "gone", "closed": int(time.time() * 1000), "c": 9}]},
              contList=conts, contSites={"site.example": 1}, autoClose=True, autoCloseAfter="12h").start()
    ids = lambda: [c["id"] for c in json.loads(p.js("JSON.stringify(S.cfg.contList)"))]
    now = lambda: next(t for t in p.tabs() if t["id"] == p.js("S.a"))
    p.send("reset", sec="privacy")
    check("C1 settings reset: the containers stay, and their sites", ids() == [1, 2] and p.js("S.cfg.contSites['site.example']") == 1, ids())
    p.js("send('set', {k:'autoClose', v:true}); send('set', {k:'autoCloseAfter', v:'12h'})")
    t = p.new(url("/box"), 2)
    p.send("dup", id=t)
    check("C2 Duplicate stays in the container", now()["c"] == 2, now())
    p.send("close", id=p.js("S.a"))
    p.send("reopen")
    check("C3 Reopen closed tab too", now()["c"] == 2 and path_of(now()["u"]) == "/box", now())
    p.send("close", id=p.js("S.a"))
    p.send("reopen-url", u=url("/box"))
    check("C4 and from the tab search", now()["c"] == 2, now())
    p.js("window.__a=[]; (o=>{window.ARCH=(l)=>{__a=l;o&&o(l)}})(window.ARCH); send('archive-get')")
    p.send("archive-open", i=0)
    check("C5 the archive too", now()["c"] == 2 and path_of(now()["u"]) == "/old", now())
    p.send("archive-open", i=0)
    check("C6 a container that no longer exists: the normal profile", now()["c"] == 0 and path_of(now()["u"]) == "/gone", now())
    p.js("window.__s=[]; (o=>{window.SESS=(l)=>{__s=l;o&&o(l)}})(window.SESS)")
    p.send("sess-save", name="boxes")
    kept = json.loads(p.js("JSON.stringify((__s.find(s=>s.n==='boxes')||{tabs:[]}).tabs.map(t=>[t.u,t.c]))"))
    check("C7 a saved session holds them", [url("/box"), 2] in kept, kept)
    had = [x["id"] for x in p.uis()]
    p.send("sess-open", sid=p.js("__s.find(s=>s.n==='boxes').id"))
    w = wait_for(lambda: [x for x in p.uis() if x["id"] not in had], 20)
    time.sleep(1)
    w = Ui(w[0])
    check("C8 and gives them back", any(t["c"] == 2 and path_of(t["u"]) == "/box" for t in w.tabs()), [(t["u"], t["c"]) for t in w.tabs()])
    w.send("quit")
    # deleted, then another one made
    p.send("cont-add", name="Third", color="green")
    n = ids()[-1]
    p.new(url("/third"), n)
    folder = lambda i: os.path.isdir(p.path(os.path.join("EBWebView", "WV2Profile_plume-c%d" % i)))
    wait_for(lambda: folder(n))
    p.send("close", id=p.js("S.a"))
    p.send("cont-del", cn=n)
    p.send("cont-add", name="Fourth", color="green")
    m = ids()[-1]
    check("C9 a new container never takes the number of a deleted one", n == 3 and m == 4, (n, m))
    check("C10 a space tied to the deleted one is free", p.js("(S.spaces.find(s=>s.id===1)||{}).cont") is None, p.js("JSON.stringify(S.spaces)"))
    p.new(url("/fourth"), m)
    wait_for(lambda: p.tab("/idle") is None, 80)
    p.send("archive-get")
    a = json.loads(p.js("JSON.stringify(__a.map(x=>[x.u,x.c]))"))
    check("C11 an inactive tab goes to the archive with its container", [url("/idle"), 2] in a, (a, p.paths()))
    p.send("cont-del", cn=m)
    p.quit()
    p.start()
    check("C12 their data is deleted at the next start", not folder(3) and not folder(4) and folder(2), [folder(i) for i in (1, 2, 3, 4)])
    p.send("cont-add", name="Fifth", color="green")
    check("C13 and their numbers never come back", ids()[-1] == 5, ids())
    p.quit()


# ---------- P ----------
def part_p():
    p = Plume("private", restore=False).start()
    p.go(url("/open"))
    pv = p.window()
    listen = "window.__t=[]; (o=>{window.toast=(...a)=>{__t.push(a[0]);o(...a)}})(window.toast); 1"
    pv.js(listen)
    p.js(listen)
    pv.go(url("/secret"))
    t = pv.js("S.a")
    pv.send("grp-new", id=t)
    g = pv.js("S.tabs.find(t=>t.id===%d).g" % t)
    pv.send("sess-save", g=g, name="hidden")
    pv.send("sess-save", name="hidden window")
    f = p.path("sessions.json")
    check("P1 nothing of an InPrivate window is written", not os.path.exists(f) or "secret" not in open(f, encoding="utf-8").read())
    check("P2 and it is not said to be saved", "sess-saved" not in pv.js("__t"), pv.js("__t"))
    pv.js("ctx={g:%d,x:10,y:10}" % g)
    check("P3 no entry to save its group", "grp-sess" not in pv.js("ctxHtml()"))
    pv.js("openPage('sessions')")
    time.sleep(1)
    check("P4 no button to save the window", pv.js("!!document.querySelector('[data-f=ss-open],[data-f=ss-import]') && !document.querySelector('[data-f=ss-save]')") is True)
    t = p.js("S.a")
    p.send("grp-new", id=t)
    g = p.js("S.tabs.find(t=>t.id===%d).g" % t)
    p.js("ctx={g:%d,x:10,y:10}" % g)
    check("P5 honest: the entry is there in a normal window", "grp-sess" in p.js("ctxHtml()"))
    p.js("setMode(null)")
    p.send("sess-save", g=g, name="mine")
    got = [(s["n"], [path_of(x["u"]) for x in s["tabs"]], len(s["groups"])) for s in p.read("sessions.json")]
    check("P6 honest: a normal group is saved, with its name", got == [("mine", ["/open"], 1)] and "sess-saved" in p.js("__t"), got)
    pv.send("quit")
    p.quit()


# ---------- N ----------
def part_n():
    a, b = "a.site.example", "b.site.example"
    ka, kb = ("site:%s:%d" % (h, P1) for h in (a, b))
    p = Plume("notes", {"notes.json": {kb: "note of b"}}, restore=False, notes=True).start()
    p.go(url("/one", a))
    t = p.js("S.a")
    p.js("ctx={id:%d}; FX.act.note({}, %d)" % (t, t))
    time.sleep(1)
    p.js("send('go', {u:%s})" % json.dumps(url("/two", b)))
    wait_for(lambda: p.js("act().t") == "two")
    p.js("$('ntx').value='note of a'; $('ntx').dispatchEvent(new Event('input',{bubbles:true}))")
    time.sleep(2)
    n = p.read("notes.json")
    check("N1 the page moved to another site: the note stays with the first", n == {kb: "note of b", ka: "note of a"}, n)
    p.js("setMode(null)")
    p.js("window.__n=NOTE_S.u; FX.act.note({}, %d); window.__m=NOTE_S.u" % t)
    check("N2 another note opened: nothing left of the one before", p.js("__m") == "", p.js("__m"))
    time.sleep(1)
    check("N3 its title names the site written to", b in p.js("noteForm()") and p.js("$('ntx').value") == "note of b", p.js("$('ntx').value"))
    p.quit()


# ---------- H ----------
def part_h():
    p = Plume("history", restore=False).start()
    p.go(url("/app"))

    def hist():
        p.send("ov", v=True)  # (a menu that opens brings the list up to date)
        p.send("ov", v=False)
        return json.loads(p.js("JSON.stringify(H.map(h=>[h.u.split('/').pop(),h.t,h.c]))"))

    for _ in range(2):
        click("/app" if open_page("/app") else "/step1", "#b")
        time.sleep(4)
    p.new(url("/end"))
    h = hist()
    check("H1 each address of a page that changes it by itself, with its title", h[:4] == [["end", "end", 1], ["step2", "step2", 1], ["step1", "step1", 1], ["app", "app", 1]], h)
    p.new(url("/map"))
    s = cdpws.session(CDP, "/map")
    s.eval("new Promise(r=>{let i=0;const f=()=>{history.replaceState({},'','/map-'+(++i));i<20?setTimeout(f,100):r(1)};f()})")
    s.eval("location.hash='part';1")
    s.close()
    time.sleep(1)
    p.new(url("/end"))
    h = [x for x in hist() if x[0].startswith("map")]
    check("H2 an address that keeps changing: one line, not twenty", h == [["map-20", "map", 1], ["map", "map", 1]], h)
    check("H3 an ordinary page counts once a visit", hist()[0] == ["end", "end", 2], hist()[:2])
    pv = p.window()
    pv.go(url("/app"))
    click("/app", "#b")
    p.js("send('new')")
    time.sleep(2)
    check("H4 nothing from an InPrivate window", hist()[0][0] == "end", hist()[:2])
    # Back from the memory of the engine or not, typed text protects the tab again
    pv.send("quit")
    p.go(url("/form"))
    on_page("/form", "window.__back=0;addEventListener('pageshow',e=>{window.__back+=e.persisted?1:0});1")
    p.go(url("/after"))
    p.send("back")
    time.sleep(2)
    log("  back/forward memory used:", on_page("/form", "window.__back"))
    p.quit()


# ---------- X ----------
def part_x():
    p = Plume("exit", {"plume.json": {"history": [{"u": "http://secret.example/", "t": "secret", "n": 1, "c": 1}]}}, restore=False, clearExit=True, clrHist=True,
              clrCookies=True, clrCache=True, clrStorage=True).start()
    p.go(url("/one"))
    old = p.proc
    p.js("send('quit')")
    time.sleep(0.25)
    going = old.poll() is None
    p.launch()  # (the one before is still clearing)
    time.sleep(20)
    wait_for(p.uis, 60)
    Ui.__init__(p, p.uis()[0])
    time.sleep(5)
    p.send("new")
    h = p.js("JSON.stringify(H.map(h=>h.u))")
    check("X1 what was being cleared does not come back", going and "secret" not in h, (going, h))
    p.send("set", k="clearExit", v=False)
    time.sleep(5)
    check("X2 nor in the file", "secret.example" not in json.dumps(p.read("plume.json")["history"]), "")
    p.quit()


# ---------- B ----------
def part_b():
    p = Plume("favorites", {"plume.json": dict(SPACES, bookmarks=[{"u": url("/fav"), "t": "Main's", "f": ""}])}, restore=False, spacesBm="separate", spacesUnload=False).start()
    bm = lambda: [(path_of(b["u"]), b["t"], b.get("sp", 0)) for b in json.loads(p.js("JSON.stringify(S.bm)"))]
    p.go(url("/fav"))
    check("B0 honest: the star is lit in its space", p.js("S.star") is True)
    p.send("space", sp=1)
    p.go(url("/fav"))
    check("B1 not in another space", p.js("S.star") is False)
    p.send("star")
    check("B2 Ctrl+D adds it there, the other one stays", bm() == [("/fav", "Main's", 0), ("/fav", "fav", 1)] and p.js("S.star") is True, bm())
    p.send("bm-set", u=url("/fav"), t="Renamed", d="")
    check("B3 renamed there only", bm() == [("/fav", "Main's", 0), ("/fav", "Renamed", 1)], bm())
    p.js("favBubble()")
    check("B4 the bubble of the star shows the one of this space", p.js("FAV.t") == "Renamed", p.js("FAV.t"))
    p.js("setMode(null)")
    p.send("bm-add", u=url("/other"), t="Other")
    p.send("bm-move", **{"from": 1, "to": 2})
    check("B5 moved", bm() == [("/fav", "Main's", 0), ("/other", "Other", 1), ("/fav", "Renamed", 1)], bm())
    p.send("star")
    check("B6 taken out there only", bm() == [("/fav", "Main's", 0), ("/other", "Other", 1)], bm())
    p.send("star")
    p.send("space-del", sp=1)
    check("B7 the space deleted: no favorite twice", bm() == [("/fav", "Main's", 0), ("/other", "Other", 0)], bm())
    p.quit()


# ---------- M ----------
def part_m():
    p = Plume("memory", restore=False, ramEvery=2, sleep=0, containers=True).start()

    class PMC(ctypes.Structure):
        _fields_ = [("cb", wintypes.DWORD), ("faults", wintypes.DWORD)] + [(n, ctypes.c_size_t) for n in ("peak", "ws", "a", "b", "c", "d", "page", "peakpage", "private")]

    psapi = ctypes.WinDLL("psapi")
    psapi.GetProcessMemoryInfo.argtypes = [wintypes.HANDLE, ctypes.c_void_p, wintypes.DWORD]

    def private():
        m = PMC(cb=ctypes.sizeof(PMC))
        psapi.GetProcessMemoryInfo(int(p.proc._handle), ctypes.byref(m), m.cb)
        return m.private / 1048576

    for i in range(6):
        p.new(url("/frames"))
    n, t0, seen = 0, time.time(), []
    end = t0 + MSECS
    p.js("window.__r=0; (o=>{window.RAM=(x)=>{__r++;o(x)}})(window.RAM); 1")
    while time.time() < end and p.proc.poll() is None:
        p.js("(async()=>{for(let i=0;i<25;i++){send('tasks',{open:true});await new Promise(r=>setTimeout(r,20))}return 1})()")
        n += 1
        if n % 8 == 0:  # tabs opened and closed during the readings
            p.js("send('new')")
            time.sleep(0.2)
            p.js("send('go',{u:%s})" % json.dumps(url("/frames")))
            p.js("send('tasks',{open:true}); S.tabs.filter(t=>t.id!==S.a).slice(0,-5).forEach(t=>send('close',{id:t.id})); send('tasks',{open:true}); 1")
        if n % 60 == 0:
            seen.append(round(private(), 1))
            log("  %4d s, %d readings, private memory %.1f MB, %d tabs" % (time.time() - t0, p.js("__r"), seen[-1], len(p.tabs())))
    alive, r = p.proc.poll() is None, p.js("__r")
    check("M1 still running, the engine never stopped", alive and p.js("(S.bar||{}).k") != "engine", r)
    check("M2 the readings do arrive", r > 100 and any(t["ram"] > 0 for t in p.tabs()), r)
    q = seen[len(seen) // 3:]
    check("M3 the memory does not grow with them", len(q) < 2 or q[-1] - q[0] < 6, seen)
    p.send("tasks", open=False)
    p.quit()


MSECS = 1800
if "=" in PARTS:
    PARTS, MSECS = PARTS.split("=")[0], int(PARTS.split("=")[1])


def run(parts, here):
    """Runs the functions `part_<letter>` of `here`, says the result and ends the program (ui_e2e.py too)."""
    for letter in parts:
        log("part", letter)
        try:
            here["part_" + letter.lower()]()
        except Exception as e:
            check("part %s runs to its end" % letter, False, repr(e))
        ps = ("Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -like '*%s*' -and $_.Name -in 'plume.exe','msedgewebview2.exe' } | "
              "ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }") % ROOT  # (only what runs on the folders made here)
        subprocess.run(["powershell", "-NoProfile", "-Command", ps], capture_output=True, creationflags=0x08000000)
        time.sleep(2)
    log("RESULT %d/%d passed" % (sum(1 for r in results if r[1]), len(results)))
    OUT.close()
    srv.shutdown()
    sys.exit(0 if all(r[1] for r in results) else 1)


if __name__ == "__main__":
    run(PARTS, globals())
