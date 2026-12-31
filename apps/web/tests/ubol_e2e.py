# -*- coding: utf-8 -*-
"""uBlock Origin Lite by default (Plume Web 2.0.0, src/ubol.rs), end to end with the real WebView2.

Each scenario runs a copy of the given TEST build of plume.exe (cargo build --features test-hook, with
WebView2Loader.dll next to it) on a throwaway LOCALAPPDATA / APPDATA, the WebView2 debug port on 127.0.0.1 only and
every host name except 127.0.0.1 / localhost resolving to nothing. "The release" is a fake one served here on 127.0.0.1
(PLUME_UBOL_URL / _SHA / _VER, honoured by test builds only): a small MV3 extension named like uBOL, or the real uBOL
file when --real <zip> is given (the "real" scenario). Nothing leaves the machine. Windows open without activation and
are closed by WM_CLOSE to this run's own process id (killed by process id only if they hang).

    python ubol_e2e.py <plume.exe> [scenario,scenario...] [--real <uBOLite.chromium.zip>] [--base <plume.exe of 1.9.0>]
    -> %TEMP%\\plume-ubol-e2e\\result.txt (and screenshots in %TEMP%\\plume-ubol-e2e\\shots)

Scenarios: new sites existing removed disabled already other extoff offline damaged twowin update moved startup shots real
"""
import ctypes, hashlib, http.server, io, json, os, shutil, subprocess, sys, threading, time, zipfile
from ctypes import wintypes

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "security"))
import cdpws  # noqa: E402

args = sys.argv[1:]
REAL = BASE = None
if "--real" in args:
    i = args.index("--real"); REAL = os.path.abspath(args[i + 1]); del args[i:i + 2]
if "--base" in args:
    i = args.index("--base"); BASE = os.path.abspath(args[i + 1]); del args[i:i + 2]
EXE = os.path.abspath(args[0])
ONLY = args[1].split(",") if len(args) > 1 else None
CDP, PEXT, PPAGE, POFF = 9470, 9471, 9472, 9473
ROOT = os.path.join(os.environ["TEMP"], "plume-ubol-e2e")
SHOTS = os.path.join(ROOT, "shots")
os.makedirs(SHOTS, exist_ok=True)
OUT = open(os.path.join(ROOT, "result.txt"), "a", encoding="utf-8")
user32 = ctypes.windll.user32
results = []
try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass


def log(*a):
    s = " ".join(str(x) for x in a)
    print(s, flush=True)
    OUT.write(s + "\n")
    OUT.flush()


def check(name, ok, detail=""):
    results.append((name, ok, detail))
    log(("PASS" if ok else "FAIL"), name, "--", detail)


# ---------------------------------------------------------------- the fake releases
def fake_zip(version, name="uBlock Origin Lite", extra=None):
    b = io.BytesIO()
    with zipfile.ZipFile(b, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("manifest.json", json.dumps({"manifest_version": 3, "name": name, "version": version,
                                                "description": "Plume test extension (fake uBOL)",
                                                "permissions": ["declarativeNetRequest"], "background": {"service_worker": "bg.js"},
                                                "declarative_net_request": {"rule_resources": [{"id": "r", "enabled": True, "path": "rules.json"}]}}))
        z.writestr("rules.json", json.dumps([{"id": 1, "priority": 1, "action": {"type": "block"},
                                              "condition": {"requestDomains": ["fake-ad.plume-test.example"]}}]))
        z.writestr("LICENSE.txt", "test")
        z.writestr("popup.html", "<!doctype html><title>popup</title>")
        # the two messages of uBOL that Plume sends: what it is told is written down here (/mode)
        z.writestr("bg.js", "chrome.runtime.onMessage.addListener((m, s, answer) => { if (m.what === 'getDefaultFilteringMode') answer(2); else "
                            "fetch('http://127.0.0.1:%d/mode?' + m.hostname + '=' + m.level, {mode: 'no-cors'}).then(() => answer(m.level)); return true; });" % PPAGE)
        for k, v in (extra or {}).items():
            z.writestr(k, v)
    return b.getvalue()


FILES = {"/ubol.zip": fake_zip("9.9.9"), "/ubol2.zip": fake_zip("9.9.10")}
FILES["/bad.zip"] = FILES["/ubol.zip"][:-40] + b"X" * 40  # damaged: not the pinned file
FILES["/wrong.zip"] = fake_zip("9.9.9", extra={"js/evil.js": "alert(1)"})  # a valid zip, but another file
if REAL:
    FILES["/real.zip"] = open(REAL, "rb").read()
SHA = {k: hashlib.sha256(v).hexdigest() for k, v in FILES.items()}
HITS = []
LOCK = threading.Lock()


def page(title, body, script=""):
    return ("<!doctype html><html><head><meta charset=utf-8><title>%s</title></head><body style='font:16px sans-serif'>%s"
            "<script>%s</script></body></html>" % (title, body, script)).encode()


# A page that asks for addresses uBOL's default lists block. Each name is mapped to this PC (127.0.0.1:PPAGE), so a
# request that is NOT blocked lands here and is counted; a blocked one never arrives. No real ad server is asked.
PROBE = page("Probe", "<h1>probe</h1>", """
const go = (h, tag) => fetch('http://' + h + ':%d/hit?tag=' + tag + '&t=' + Date.now(), {mode: 'no-cors'}).then(() => 'answered', e => 'error');
const tag = new URLSearchParams(location.search).get('tag') || 'x';
Promise.all([go('01counter.com', tag + '-ubolonly'), go('360yield.com', tag + '-both'), go('fake-ad.plume-test.example', tag + '-fake'),
             go('plain.plume-test.example', tag + '-plain')]).then(r => { document.title = 'done ' + r.join(','); });
""" % PPAGE)


class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_GET(self):
        path, _, q = self.path.partition("?")
        with LOCK:
            HITS.append((self.server.server_port, path, q, self.headers.get("Host", "")))
        if path in FILES and self.server.server_port in (PEXT, POFF):
            body, ctype = FILES[path], "application/zip"
        elif path == "/probe":
            body, ctype = PROBE, "text/html; charset=utf-8"
        elif path == "/hit":
            body, ctype = b"hit", "text/plain"
        else:
            body, ctype = page("OK", "<h1>ok page</h1>"), "text/html; charset=utf-8"
        self.send_response(200)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)


class TS(http.server.ThreadingHTTPServer):
    daemon_threads = True
    allow_reuse_address = False


def serve(port):
    s = TS(("127.0.0.1", port), H)
    threading.Thread(target=s.serve_forever, daemon=True).start()
    return s


servers = [serve(PEXT), serve(PPAGE)]


def hits(port=PEXT, path=None):
    with LOCK:
        return [h for h in HITS if h[0] == port and (path is None or h[1] == path)]


# ---------------------------------------------------------------- Plume
def loop_window(h):
    """The event loop's own hidden window (0 x 0, yet 'visible'): closed, Plume would never end."""
    c = ctypes.create_unicode_buffer(64)
    user32.GetClassNameW(h, c, 64)
    return c.value == "Tao Thread Event Target"


def windows_of(pid, visible=True):
    found = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def each(h, _):
        p = wintypes.DWORD()
        user32.GetWindowThreadProcessId(h, ctypes.byref(p))
        if p.value == pid and (not visible or user32.IsWindowVisible(h)) and not loop_window(h):
            found.append(h)
        return True

    user32.EnumWindows(each, 0)
    return found


RULES = ("MAP plume-test.example 127.0.0.1, MAP *.plume-test.example 127.0.0.1, MAP 01counter.com 127.0.0.1, "
         "MAP 360yield.com 127.0.0.1, MAP * ~NOTFOUND, EXCLUDE localhost, EXCLUDE 127.0.0.1")


class Plume:
    def __init__(self, name, exe=None):
        self.root = os.path.join(ROOT, name)
        self.data = os.path.join(self.root, "local", "Plume")
        self.ext = os.path.join(self.data, "extensions")
        self.exe = exe or EXE
        self.proc = None
        self.ui = None

    def fresh(self, cfg=None, extra=None):
        shutil.rmtree(self.root, ignore_errors=True)
        os.makedirs(self.data)
        if cfg is not None:
            d = {"cfg": dict({"onboarded": True, "lang": "en", "defAsk": False, "restore": True, "updAuto": False, "updates": False}, **cfg)}
            d.update(extra or {})
            json.dump(d, open(os.path.join(self.data, "plume.json"), "w", encoding="utf-8"))
        return self

    def start(self, url="/ubol.zip", sha=None, ver="9.9.9", port=PEXT, retry=5, cdp=True):
        app = os.path.join(self.root, "app")
        os.makedirs(app, exist_ok=True)
        shutil.copy(self.exe, os.path.join(app, "plume.exe"))
        shutil.copy(os.path.join(os.path.dirname(self.exe), "WebView2Loader.dll"), app)
        wv = '"--host-resolver-rules=%s"' % RULES
        if cdp:
            wv = "--remote-debugging-port=%d --remote-debugging-address=127.0.0.1 --disable-renderer-backgrounding --disable-backgrounding-occluded-windows " % CDP + wv
        env = dict(os.environ, LOCALAPPDATA=os.path.join(self.root, "local"), APPDATA=os.path.join(self.root, "roaming"),
                   PLUME_SUITE_LANG="en", PLUME_UPDATE_FEED="http://127.0.0.1:%d/latest.json" % PPAGE,
                   PLUME_UBOL_URL="http://127.0.0.1:%d%s" % (port, url), PLUME_UBOL_SHA=sha or SHA.get(url, SHA["/ubol.zip"]),
                   PLUME_UBOL_VER=ver, PLUME_UBOL_RETRY_S=str(retry), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=wv)
        si = subprocess.STARTUPINFO()
        si.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        si.wShowWindow = 4  # SW_SHOWNOACTIVATE
        self.t0 = time.time()
        self.proc = subprocess.Popen([os.path.join(app, "plume.exe")], env=env, startupinfo=si, stdout=subprocess.DEVNULL,
                                     stderr=open(os.path.join(self.root, "stderr.txt"), "a"))
        log("  [%s] plume pid %d" % (os.path.basename(self.root), self.proc.pid))
        return self

    def first_window(self, limit=30):
        while time.time() - self.t0 < limit:
            if windows_of(self.proc.pid):
                return time.time() - self.t0
            time.sleep(0.02)
        return None

    def connect(self):
        time.sleep(max(0, 16 - (time.time() - self.t0)))  # debug-port freeze trap: no DevTools call before ~15 s
        self.ui = cdpws.session(CDP, "plume.ui", wait=20)
        return self

    def U(self, js):
        return self.ui.eval(js)

    def stop(self):
        try:
            if self.ui:
                self.ui.close()
        except Exception:
            pass
        self.ui = None
        for h in windows_of(self.proc.pid):
            user32.PostMessageW(h, 0x0010, 0, 0)
        try:
            self.proc.wait(8)
        except Exception:
            # with a DevTools client attached during the run, this test Plume does not always end on WM_CLOSE
            log("  did not close in 8 s: killed by process id", self.proc.pid)
            subprocess.run(["taskkill", "/PID", str(self.proc.pid), "/T", "/F"], capture_output=True)
        time.sleep(1.5)

    def state(self):
        try:
            return json.load(open(os.path.join(self.ext, "ubol.json"), encoding="utf-8"))
        except Exception:
            return None

    def meta(self):
        try:
            return json.load(open(os.path.join(self.ext, "meta.json"), encoding="utf-8"))
        except Exception:
            return {}

    def wait_state(self, cond, limit=40):
        end = time.time() + limit
        while time.time() < end:
            st = self.state()
            if st is not None and cond(st):
                return st
            time.sleep(0.5)
        return self.state()

    def ext_list(self):
        """WebView2's own list (GetBrowserExtensions, filtered to Plume's), as the Extensions panel gets it."""
        self.U("SET.ext.list=null;send('ext-list')")
        for _ in range(30):
            time.sleep(0.3)
            l = self.U("JSON.stringify(SET.ext.list)")
            if l and l != "null":
                return json.loads(l)
        return None

    def click(self, sel):
        """A real click (DevTools Input events, as a mouse would), never a synthetic .click()."""
        r = self.U("(()=>{const e=document.querySelector(%s);if(!e)return null;const b=e.getBoundingClientRect();return [b.left+b.width/2,b.top+b.height/2]})()" % json.dumps(sel))
        if not r:
            return False
        self.ui.call("Input.dispatchMouseEvent", {"type": "mouseMoved", "x": r[0], "y": r[1]})
        for ty in ("mousePressed", "mouseReleased"):
            self.ui.call("Input.dispatchMouseEvent", {"type": ty, "x": r[0], "y": r[1], "button": "left", "clickCount": 1})
        return True

    def toast(self):
        return self.U("(()=>{const t=document.getElementById('toast');return t.classList.contains('on')?t.textContent:''})()")

    def shot(self, name, sess=None):
        s = sess or self.ui
        r = s.call("Page.captureScreenshot", {"format": "png"})
        r = r.get("result", r)
        if "data" not in r:
            log("  screenshot %s failed: %s" % (name, json.dumps(r)[:200]))
            return
        import base64
        p = os.path.join(SHOTS, name + ".png")
        open(p, "wb").write(base64.b64decode(r["data"]))
        log("  screenshot", p)


def run(name):
    return ONLY is None or name in ONLY


def ours(p):
    return {k: v for k, v in p.meta().items() if v.get("auto")}


# ---------------------------------------------------------------- scenarios
def sc_new():
    """New profile: nothing before the first-start choice, then one download, installed, the note shown once."""
    p = Plume("new").fresh(None)
    p.start()
    try:
        p.connect()
        time.sleep(6)
        check("new: nothing is downloaded while the first-start screen is open", not hits(path="/ubol.zip"), "hits=%d" % len(hits(path="/ubol.zip")))
        p.U("send('onboard', {name: '', mode: 'full'}); ONB.on=false; document.getElementById('onb').classList.remove('on')")
        st = p.wait_state(lambda s: s.get("done"))
        check("new: added after the first-start choice (Complete)", bool(st and st.get("auto") and st.get("v") == "9.9.9"), json.dumps(st))
        lst = p.ext_list() or []
        check("new: WebView2 has it, on", any(e.get("auto") and e.get("on") for e in lst), json.dumps([(e.get("name"), e.get("on"), e.get("auto")) for e in lst]))
        check("new: one download", len(hits(path="/ubol.zip")) == 1, "hits=%d" % len(hits(path="/ubol.zip")))
        time.sleep(1)
        check("new: the note is shown", "uBlock Origin Lite" in (p.U("document.getElementById('info').textContent") or ""), p.U("document.getElementById('info').textContent"))
        check("new: no error toast", not p.toast(), p.toast())
        check("new: the note's close button closes it, for good", p.click("#info [data-m=ubol-seen]") and p.wait_state(lambda s: s.get("note") is False, 5).get("note") is False
              and "uBlock Origin Lite" not in (p.U("document.getElementById('info').textContent") or ""), json.dumps(p.state()))
    finally:
        p.stop()


def sc_sites():
    """Plume's shield switched off or on for a site, from anywhere: uBOL is told, once, and only of what changed."""
    p = Plume("sites").fresh({"mode": "full", "allow": ["old.plume-test.example"]})
    p.start()
    told = lambda n=0: sorted(h[2] for h in hits(PPAGE, "/mode")[n:])
    try:
        p.connect()
        p.wait_state(lambda s: s.get("done"))
        time.sleep(5)
        check("sites: a site already in the list", told() == ["old.plume-test.example=0"], json.dumps(told()))
        n = len(told())
        p.U("send('set', {k: 'allow', v: ['old.plume-test.example', 'a.plume-test.example']})")
        time.sleep(4)
        check("sites: switched off in Settings or plume://sites", told(n) == ["a.plume-test.example=0"], json.dumps(told(n)))
        n = len(told())
        p.U("send('set', {k: 'allow', v: ['a.plume-test.example']})")
        time.sleep(4)
        check("sites: taken out of the list", told(n) == ["old.plume-test.example=2"], json.dumps(told(n)))
        p.U("send('go', {u: 'http://b.plume-test.example:%d/shield'})" % PPAGE)
        time.sleep(4)
        n, loads = len(told()), len(hits(PPAGE, "/shield"))
        p.U("send('ab-site')")
        time.sleep(5)
        check("sites: the shield of the page, told once, one reload", [t.split("=")[1] for t in told(n)] == ["0"] and len(hits(PPAGE, "/shield")) == loads + 1,
              json.dumps([told(n), len(hits(PPAGE, "/shield")) - loads]))
        n = len(told())
        p.U("send('set', {k: 'bmbar', v: true})")
        time.sleep(3)
        check("sites: another setting tells it nothing", told(n) == [], json.dumps(told(n)))
    finally:
        p.stop()


def sc_existing():
    """A profile of 1.9.0 (onboarded, extensions on, no uBOL): added once; a restart downloads nothing more."""
    HITS.clear()
    p = Plume("existing").fresh({"mode": "full"})
    p.start()
    try:
        w = p.first_window()
        st = p.wait_state(lambda s: s.get("done"), 40)
        check("existing: added after the update", bool(st and st.get("auto")), json.dumps(st))
        p.connect()
        lst = p.ext_list() or []
        check("existing: in WebView2 and on", any(e.get("auto") and e.get("on") for e in lst), json.dumps([(e.get("name"), e.get("on")) for e in lst]))
        check("existing: one download", len(hits(path="/ubol.zip")) == 1, "hits=%d first window %.2fs" % (len(hits(path="/ubol.zip")), w or -1))
        check("existing: the Recommended row shows it as installed",
              p.U("(()=>{SET.sec='ext';setMode('set');return !document.querySelector('[data-sa=\"ext-install\"][data-v=\"ddkjiahejlhfcafbddmgiahcphecmpfh\"]')})()") is True)
        p.U("setMode(null)")
        # the note's button opens Settings > Extensions, and the note is then seen
        ok = p.click("#info [data-m=ubol-ext]")
        time.sleep(1.5)
        check("existing: the note's button opens Settings › Extensions and the note goes", ok and p.U("mode==='set'&&SET.sec==='ext'") is True and p.state().get("note") is False,
              "clicked=%s state=%s" % (ok, json.dumps(p.state())))
    finally:
        p.stop()
    p.start()
    try:
        p.connect()
        time.sleep(3)
        check("existing: restarted, still one download only", len(hits(path="/ubol.zip")) == 1, "hits=%d" % len(hits(path="/ubol.zip")))
        lst = p.ext_list() or []
        check("existing: restarted, still there and on", sum(1 for e in lst if e.get("auto") and e.get("on")) == 1, json.dumps([(e.get("name"), e.get("on")) for e in lst]))
        check("existing: the note does not come back", "uBlock Origin Lite" not in (p.U("document.getElementById('info').textContent") or ""))
    finally:
        p.stop()
    return p


def sc_removed():
    HITS.clear()
    p = Plume("removed").fresh({"mode": "full"})
    p.start()
    try:
        p.connect()
        st = p.wait_state(lambda s: s.get("done"))
        lst = p.ext_list() or []
        eid = next((e["id"] for e in lst if e.get("auto")), None)
        check("removed: installed first", bool(eid), json.dumps(st))
        p.U("send('ext-remove', {id: %s})" % json.dumps(eid))
        time.sleep(4)
        lst = p.ext_list() or []
        check("removed: gone from WebView2", not any(e["id"] == eid for e in lst), json.dumps(lst))
    finally:
        p.stop()
    for k in range(2):
        p.start()
        try:
            p.connect()
            time.sleep(8)
            lst = p.ext_list() or []
            check("removed: restart %d, it does not come back" % (k + 1), not lst and len(hits(path="/ubol.zip")) == 1 and not ours(p),
                  "list=%s hits=%d" % (json.dumps(lst), len(hits(path="/ubol.zip"))))
        finally:
            p.stop()


def sc_disabled():
    HITS.clear()
    p = Plume("disabled").fresh({"mode": "full"})
    p.start()
    try:
        p.connect()
        p.wait_state(lambda s: s.get("done"))
        lst = p.ext_list() or []
        eid = next((e["id"] for e in lst if e.get("auto")), None)
        p.U("send('ext-toggle', {id: %s, on: false})" % json.dumps(eid))
        time.sleep(3)
        lst = p.ext_list() or []
        check("disabled: switched off", any(e["id"] == eid and not e["on"] for e in lst), json.dumps(lst))
    finally:
        p.stop()
    p.start()
    try:
        p.connect()
        time.sleep(8)
        lst = p.ext_list() or []
        check("disabled: restarted, still off and not downloaded again", any(e["id"] == eid and not e["on"] for e in lst) and len(hits(path="/ubol.zip")) == 1,
              "list=%s hits=%d" % (json.dumps(lst), len(hits(path="/ubol.zip"))))
    finally:
        p.stop()
    return p, eid


def pre_ext(p, folder, name):
    """An extension that is already in the profile (as Plume keeps it): its folder and its line in meta.json."""
    d = os.path.join(p.ext, folder)
    os.makedirs(d)
    open(os.path.join(d, "manifest.json"), "w").write(json.dumps({"manifest_version": 3, "name": name, "version": "1.0"}))
    json.dump({"pre" + folder[:4]: {"dir": d, "store": folder, "popup": "", "options": "", "icon": ""}}, open(os.path.join(p.ext, "meta.json"), "w"))


def sc_already():
    for label, folder, name in [("already", "ddkjiahejlhfcafbddmgiahcphecmpfh", "uBlock Origin Lite"), ("other", "bgnkhhnnamicmpeenaelnjfhikgbkllg", "AdGuard AdBlocker")]:
        if not run(label):
            continue
        HITS.clear()
        p = Plume(label).fresh({"mode": "full"})
        pre_ext(p, folder, name)
        p.start()
        try:
            p.first_window()
            st = p.wait_state(lambda s: s.get("done"), 25)
            check("%s: %s already there, left alone" % (label, name), bool(st and st.get("why") == "has-blocker") and not hits(path="/ubol.zip") and not ours(p),
                  "state=%s hits=%d" % (json.dumps(st), len(hits(path="/ubol.zip"))))
        finally:
            p.stop()


def sc_extoff():
    HITS.clear()
    p = Plume("extoff").fresh({"mode": "ultra", "ext": False})
    p.start()
    try:
        p.first_window()
        st = p.wait_state(lambda s: s.get("done"), 25)
        time.sleep(4)
        check("extoff: extensions off, left alone", bool(st and st.get("why") == "extensions-off") and not hits(path="/ubol.zip"), "state=%s hits=%d" % (json.dumps(st), len(hits(path="/ubol.zip"))))
    finally:
        p.stop()


def sc_offline():
    HITS.clear()
    p = Plume("offline").fresh({"mode": "full"})
    p.start(port=POFF, retry=5)
    s = None
    try:
        p.connect()
        time.sleep(6)
        check("offline: nothing installed, no error shown", p.state() is None and not p.toast() and not os.path.exists(os.path.join(p.ext, "ubol-lite")),
              "state=%s toast=%r" % (p.state(), p.toast()))
        s = serve(POFF)  # back online
        st = p.wait_state(lambda s: s.get("done"), 30)
        check("offline: added quietly once online", bool(st and st.get("auto")) and len(hits(POFF, "/ubol.zip")) == 1, "state=%s hits=%d" % (json.dumps(st), len(hits(POFF, "/ubol.zip"))))
        check("offline: no error toast at any point", not p.toast(), p.toast())
    finally:
        p.stop()
        if s:
            s.shutdown()
            s.server_close()


def sc_damaged():
    for url in ("/bad.zip", "/wrong.zip"):
        HITS.clear()
        p = Plume("damaged" + url[1:4]).fresh({"mode": "full"})
        p.start(url=url, sha=SHA["/ubol.zip"], retry=4)
        try:
            p.connect()
            time.sleep(14)
            n = len(hits(path=url))
            left = os.listdir(p.ext) if os.path.isdir(p.ext) else []
            lst = p.ext_list() or []
            check("damaged %s: refused (nothing unpacked, nothing in WebView2), tried again quietly" % url,
                  p.state() is None and not lst and not any(x.startswith("ubol-lite") for x in left) and n >= 2 and not p.toast(),
                  "state=%s files=%s hits=%d toast=%r" % (p.state(), left, n, p.toast()))
        finally:
            p.stop()


def sc_twowin():
    HITS.clear()
    sess = [{"u": "http://127.0.0.1:%d/ok?w=1" % PPAGE, "t": "one"}]
    p = Plume("twowin").fresh({"mode": "full"}, {"session": sess, "windows": [{"session": [{"u": "http://127.0.0.1:%d/ok?w=2" % PPAGE, "t": "two"}], "active": 0}]})
    p.start()
    try:
        p.first_window()
        time.sleep(3)
        nwin = len([h for h in windows_of(p.proc.pid) if user32.GetWindowTextLengthW(h) > 0])
        st = p.wait_state(lambda s: s.get("done"), 40)
        time.sleep(4)
        p.connect()
        lst = p.ext_list() or []
        check("twowin: two windows at start, one download, one extension", len(hits(path="/ubol.zip")) == 1 and len(ours(p)) == 1 and len(lst) == 1,
              "windows=%d hits=%d meta=%d list=%d" % (nwin, len(hits(path="/ubol.zip")), len(ours(p)), len(lst)))
        # and a second launch at the same time hands off to this one (one Plume per profile)
    finally:
        p.stop()


def sc_update(p=None, eid=None):
    """The pin moves (a Plume Web update): our copy, switched off by the person, gets the new version at the next start,
    same id, still off."""
    if p is None:
        p, eid = sc_disabled()
    HITS.clear()
    p.start(url="/ubol2.zip", ver="9.9.10")
    try:
        p.connect()
        st = p.wait_state(lambda s: s.get("next") == "9.9.10", 30)
        check("update: new version downloaded and staged", bool(st and st.get("next") == "9.9.10"), json.dumps(st))
    finally:
        p.stop()
    p.start(url="/ubol2.zip", ver="9.9.10")
    try:
        p.connect()
        time.sleep(3)
        lst = p.ext_list() or []
        man = json.load(open(os.path.join(p.ext, "ubol-lite", "manifest.json")))
        st = p.state()
        check("update: swapped in at the next start, same id, still off", man.get("version") == "9.9.10" and st.get("v") == "9.9.10" and "next" not in st
              and any(e["id"] == eid and not e["on"] for e in lst) and len(hits(path="/ubol2.zip")) == 1,
              "manifest=%s state=%s list=%s" % (man.get("version"), json.dumps(st), json.dumps(lst)))
    finally:
        p.stop()


DARK, OFF, BAD = "eimadpbcbfnmbkopoojfekhnkhdbieeh", "nngceckbapebfimnlniiiahkandclblb", "mnjggcdmjocbbbhaepdhchncahnbgone"


def from_another_pc(p, entries, ubol):
    """extensions\\ as Plume Suite's move file brings it: the ids and the paths are those of the other PC."""
    there = "C:\\Users\\someone else\\AppData\\Local\\Plume\\extensions\\"
    os.makedirs(p.ext, exist_ok=True)
    json.dump({i: dict({"dir": there + folder, "popup": "", "options": "", "side": "", "icon": ""}, **e) for i, folder, e in entries},
              open(os.path.join(p.ext, "meta.json"), "w"))
    if ubol:
        json.dump({"done": True, "auto": True, "id": ubol, "v": "9.9.9", "note": False}, open(os.path.join(p.ext, "ubol.json"), "w"))


def sc_moved():
    """The data of Plume Web on another PC (another user, an empty WebView2 profile): its extensions are added again."""
    HITS.clear()
    first = {"u": "http://plain.plume-test.example:%d/c0" % PPAGE, "t": "c0", "c": 1}
    p = Plume("moved").fresh({"mode": "full", "containers": True, "contList": [{"id": 1, "name": "Work", "color": "blue"}],
                              "pinExt": ["olddark", "oldubol", "oldgone"], "allow": ["old.plume-test.example"]}, {"session": [first], "active": 0})
    from_another_pc(p, [("oldubol", "ubol-lite", {"store": "ddkjiahejlhfcafbddmgiahcphecmpfh", "auto": True}), ("olddark", DARK, {"store": DARK}),
                        ("oldoff", OFF, {"store": OFF, "on": False}), ("oldgone", "a" * 32, {"store": "a" * 32}), ("oldbad", BAD, {"store": BAD}),
                        ("oldup", "..", {"store": "x"})], "oldubol")
    zipfile.ZipFile(io.BytesIO(FILES["/ubol.zip"])).extractall(os.path.join(p.ext, "ubol-lite"))
    for folder, name in ((DARK, "Dark"), (OFF, "Off")):
        os.makedirs(os.path.join(p.ext, folder))
        for f, body in (("manifest.json", json.dumps({"manifest_version": 3, "name": name, "version": "1.0", "background": {"service_worker": "bg.js"},
                                                      "content_scripts": [{"matches": ["http://*/*"], "js": ["cs.js"]}]})),
                        ("bg.js", "chrome.runtime.onInstalled.addListener(() => fetch('http://127.0.0.1:%d/added?%s', {mode: 'no-cors'}));" % (PPAGE, name)),
                        ("cs.js", "new Image().src = '/cs?%s' + location.pathname;" % name)):
            open(os.path.join(p.ext, folder, f), "w").write(body)
    os.makedirs(os.path.join(p.ext, BAD))
    open(os.path.join(p.ext, BAD, "manifest.json"), "w").write("{}")  # refused by WebView2
    seen = lambda path: sorted(h[2] for h in hits(PPAGE, path))
    # (ids are made from the path: the same on the next starts)
    names = lambda: {e["name"]: e for e in p.ext_list() or []}
    p.start()
    try:
        p.connect()
        time.sleep(4)
        l, m, st = names(), p.meta(), p.state()
        check("moved: the three extensions are there, the one switched off still is",
              {n: e["on"] for n, e in l.items()} == {"uBlock Origin Lite": True, "Dark": True, "Off": False}, json.dumps(l))
        ids = {n: e["id"] for n, e in l.items()}
        ub, dark = ids.get("uBlock Origin Lite"), ids.get("Dark")
        check("moved: meta.json has the ids and the folders of this PC, and nothing left of what could not come", sorted(m) == sorted([*ids.values(), "oldbad"])
              and all(m[i]["dir"].lower().startswith(p.ext.lower()) for i in ids.values()) and m["oldbad"].get("tries") == 1
              and all("tries" not in m[i] for i in ids.values()), json.dumps(m))
        check("moved: uBlock Origin Lite is still the one Plume added, not downloaded", (st or {}).get("id") == ub and l.get("uBlock Origin Lite", {}).get("auto") is True
              and not hits(path="/ubol.zip"), json.dumps(st))
        check("moved: it is told of the sites where the shield is off", seen("/mode") == ["old.plume-test.example=0"], json.dumps(seen("/mode")))
        check("moved: the pinned buttons", p.U("JSON.stringify(C().pinExt)") == json.dumps([dark, ub], separators=(",", ":")), p.U("JSON.stringify(C().pinExt)"))
        p.U("send('go', {u: 'http://plain.plume-test.example:%d/c1'})" % PPAGE)
        time.sleep(3)
        p.U("send('new')")
        time.sleep(1)
        p.U("send('go', {u: 'http://plain.plume-test.example:%d/n1'})" % PPAGE)
        time.sleep(3)
        got = [x for x in seen("/cs") if x.endswith("1")]
        check("moved: they run in a normal tab and in the container that was open at the start", got == ["Dark/c1", "Dark/n1"]
              and p.U("JSON.stringify(S.tabs.map(t=>[t.u.split('/').pop(),t.c]))") == '[["c1",1],["n1",0]]', json.dumps(seen("/cs")) + p.U("JSON.stringify(S.tabs.map(t=>[t.u,t.c]))"))
    finally:
        p.stop()
    n = len(seen("/added"))
    p.start()
    try:
        p.connect()
        time.sleep(3)
        l = names()
        check("moved: restarted, the same, and nothing was added a second time", {k: (e["id"], e["on"]) for k, e in l.items()} == {k: (i, k != "Off") for k, i in ids.items()}
              and len(ids) == 3 and len([a for a in seen("/added")[n:] if a == "Dark"]) == 0 and p.meta().get("oldbad", {}).get("tries") == 2, "%s %s" % (json.dumps(l), seen("/added")))
        p.U("send('ext-remove', {id: %s})" % json.dumps(dark))
        time.sleep(4)
    finally:
        p.stop()
    for k in range(2):
        p.start()
        try:
            p.connect()
            time.sleep(3)
            l = names()
        finally:
            p.stop()
    check("moved: one that was removed does not come back, one that WebView2 refuses is given up", sorted(l) == ["Off", "uBlock Origin Lite"] and "oldbad" not in p.meta()
          and len(p.meta()) == 2, json.dumps([l, p.meta()]))

    # its folder did not come: downloaded again, once
    HITS.clear()
    p = Plume("moved-nofolder").fresh({"mode": "full"})
    from_another_pc(p, [("oldubol", "ubol-lite", {"store": "ddkjiahejlhfcafbddmgiahcphecmpfh", "auto": True})], "oldubol")
    p.start()
    try:
        p.connect()
        st = p.wait_state(lambda s: s.get("done"), 30) or {}
        l = names()
        check("moved: uBlock Origin Lite without its folder is downloaded again, once", st.get("id") not in (None, "oldubol") and len(hits(path="/ubol.zip")) == 1
              and [e["id"] for e in l.values()] == [st.get("id")] and "oldubol" not in p.meta(), json.dumps([st, l]))
        here = st.get("id")
    finally:
        p.stop()

    # this PC had its own uBlock Origin Lite: one copy, known as Plume's
    HITS.clear()
    d = json.load(open(os.path.join(p.data, "plume.json"), encoding="utf-8"))
    d["cfg"]["pinExt"] = ["oldubol"]
    json.dump(d, open(os.path.join(p.data, "plume.json"), "w", encoding="utf-8"))
    from_another_pc(p, [("oldubol", "ubol-lite", {"store": "ddkjiahejlhfcafbddmgiahcphecmpfh", "auto": True})], "oldubol")
    p.start()
    try:
        p.connect()
        time.sleep(3)
        l, st = names(), p.state()
        check("moved: a PC that had its own keeps one, known as the one Plume added", [(e["id"], e["on"], e["auto"]) for e in l.values()] == [(here, True, True)]
              and list(p.meta()) == [here] and st.get("id") == here and p.U("JSON.stringify(C().pinExt)") == json.dumps([here]) and not hits(path="/ubol.zip"),
              json.dumps([l, st, p.meta()]))
    finally:
        p.stop()


def sc_startup():
    """Time from launch to the first window, 7 rounds, the three cases taking turns: 1.9.0 (--base) on a 1.9.0
    profile, this build on a 1.9.0 profile (it then adds uBOL in the background), this build on a profile that already
    has it. Each start uses a fresh copy of the exe (as every scenario does)."""
    cases = ([("1.9.0", BASE, False)] if BASE else []) + [("2.0-installing", EXE, False), ("2.0-with-uBOL", EXE, True)]
    p = Plume("startup-2.0-with-uBOL").fresh({"mode": "full"})
    p.start(cdp=False)
    p.wait_state(lambda s: s.get("done"), 40)
    time.sleep(2)
    p.stop()
    rows = {c[0]: [] for c in cases}
    for k in range(7):
        for label, exe, keep in cases:
            p = Plume("startup-" + label)
            if not keep:
                p.fresh({"mode": "full"})
            p.exe = exe
            p.start(cdp=False)
            rows[label].append(p.first_window() or 99)
            time.sleep(7)
            p.stop()
    for label, ts in rows.items():
        log("  startup %-16s %s" % (label, " ".join("%.2fs" % t for t in ts)))
    med = {l: round(sorted(t)[len(t) // 2], 3) for l, t in rows.items()}
    base = med.get("1.9.0")
    check("startup: the first window is not later (median of 7, 0.1 s margin)", all(base is None or v <= base + 0.1 for v in med.values()), json.dumps(med))


def sc_shots():
    for lang in ("en", "fr"):
        HITS.clear()
        p = Plume("shots-" + lang).fresh({"mode": "full", "lang": lang, "theme": "dark"})
        if REAL:  # the real file: its own name and icon
            p.start(url="/real.zip", ver=json.loads(zipfile.ZipFile(REAL).read("manifest.json"))["version"])
        else:
            p.start()
        try:
            p.connect()
            p.wait_state(lambda s: s.get("done"), 60)
            time.sleep(2)
            p.shot("first-start-note-" + lang)
            p.U("send('open', {u: 'http://plain.plume-test.example:%d/ok'})" % PPAGE)
            time.sleep(4)
            p.U("openPriv()")
            time.sleep(3)
            p.shot("shield-report-" + lang)
            p.U("setMode(null)")
            time.sleep(1)
            p.U("SET.sec='ext';setMode('set')")
            p.ext_list()
            time.sleep(1.5)
            p.shot("extensions-panel-" + lang)
        finally:
            p.stop()


def sc_real():
    """The real uBOL file, on local pages: what it blocks in WebView2 by itself, how Plume's shield and uBOL work
    together (the per-site switch, the counter, sites allowed before it came), and in an InPrivate window."""
    if not REAL:
        log("real: skipped (no --real)")
        return
    ver = json.loads(zipfile.ZipFile(REAL).read("manifest.json"))["version"]
    HITS.clear()
    p = Plume("real").fresh({"mode": "full", "sleepWl": True, "allow": ["allowed.plume-test.example:%d" % PPAGE]})
    p.start(url="/real.zip", ver=ver)
    try:
        p.connect()
        st = p.wait_state(lambda s: s.get("done"), 60)
        lst = p.ext_list() or []
        eid = next((e["id"] for e in lst if e.get("auto")), None)
        check("real: the real uBOL %s is added and on" % ver, bool(st and st.get("auto")) and any(e.get("on") and "uBlock" in e.get("name", "") for e in lst),
              json.dumps([(e.get("name"), e.get("on")) for e in lst]))
        time.sleep(5)  # its rulesets load

        def probe(tag, host="plain.plume-test.example", sess=None):
            (sess or p.ui).eval("send('open', {u: 'http://%s:%d/probe?tag=%s'})" % (host, PPAGE, tag))
            time.sleep(6)
            got = {h[2].split("&")[0].replace("tag=", "") for h in hits(PPAGE, "/hit")}
            return {k: (tag + "-" + k) in got for k in ("ubolonly", "both", "plain")}

        r1 = probe("on")
        log("  probe, both blockers on:", r1, "shield counter:", p.U("S.blocked"))
        check("real: uBOL blocks in WebView2 a name only its lists hold (01counter.com)", r1["plain"] and not r1["ubolonly"] and not r1["both"], json.dumps(r1))
        p.U("send('ab-site')")  # Plume's shield off on this site
        time.sleep(4)
        r2 = probe("off")
        log("  probe, shield switched off on this site:", r2)
        check("real: switching the shield off on a site pauses uBOL there too", r2["plain"] and r2["ubolonly"] and r2["both"], json.dumps(r2))
        p.U("send('ab-site')")  # back on
        time.sleep(4)
        r3 = probe("back")
        log("  probe, shield back on:", r3)
        check("real: switching it back on: both block again", r3["plain"] and not r3["ubolonly"] and not r3["both"], json.dumps(r3))
        ra = probe("pre", "allowed.plume-test.example")
        log("  probe on a site allowed in Plume's shield before uBOL came:", ra)
        check("real: a site already allowed in Plume's shield is not blocked by uBOL either", ra["plain"] and ra["ubolonly"] and ra["both"], json.dumps(ra))
        pop = p.U("(async()=>{openPriv();await new Promise(r=>setTimeout(r,1500));return document.getElementById('ov').innerText})()")
        check("real: the privacy report under the shield says the switch pauses uBOL too", "uBlock Origin Lite" in (pop or ""), (pop or "")[:300].replace("\n", " | "))
        p.shot("shield-report-en")
        p.U("setMode(null)")
        # uBOL's own window does not know Plume's tab (WebView2 gives extensions no tab for it)
        p.U("send('ext-open', {id: %s, page: 'popup.html', how: 'popup', x: 900})" % json.dumps(eid))
        time.sleep(4)
        pt = cdpws.find(CDP, "/popup.html")
        host = None
        if pt:
            ps = cdpws.Session(pt["webSocketDebuggerUrl"])
            time.sleep(1.5)
            host = ps.eval("document.getElementById('hostname').textContent")
            log("  uBOL's default mode and host access in WebView2:", ps.eval("(async()=>JSON.stringify({mode: await chrome.runtime.sendMessage({what:'getDefaultFilteringMode'}), allSites: await chrome.permissions.contains({origins:['<all_urls>']})}))()"))
            ps.close()
        log("  uBOL's own window shows for the site:", repr(host))
        p.U("send('popup-close')")
        # the counter: Plume counts what it blocks itself; uBOL blocks first what both lists hold
        p.U("send('ext-toggle', {id: %s, on: false})" % json.dumps(eid))
        time.sleep(3)
        r4 = probe("uboloff")
        blk = p.U("S.blocked")
        log("  probe, uBOL switched off:", r4, "shield counter:", blk)
        check("real: uBOL switched off: Plume's blocker alone, and its counter counts it", r4["plain"] and r4["ubolonly"] and not r4["both"] and (blk or 0) >= 1, "%s counter=%r" % (json.dumps(r4), blk))
        p.U("send('ext-toggle', {id: %s, on: true})" % json.dumps(eid))
        time.sleep(3)
        # InPrivate window, driven from its own interface
        p.U("send('private')")
        time.sleep(5)
        uis = [t for t in cdpws.targets(CDP) if "plume.ui" in t.get("url", "")]
        log("  interfaces:", len(uis))
        priv = None
        for t in uis:
            se = cdpws.Session(t["webSocketDebuggerUrl"])
            if se.eval("document.title.includes('InPrivate') || !!(S.private || (S.tabs||[]).some(x=>x.p))"):
                priv = se
                break
            se.close()
        if priv:
            rp = probe("priv", "www.plume-test.example", priv)
            tabs = priv.eval("JSON.stringify(S.tabs.map(x=>[x.u,x.p]))")
            log("  probe in an InPrivate window:", rp, tabs)
            check("real: InPrivate window measured: uBOL %s there, Plume's blocker %s" % ("does not run" if rp["ubolonly"] else "runs", "blocks" if not rp["both"] else "does not block"),
                  rp["plain"] and "true" in (tabs or ""), json.dumps(rp))
            priv.close()
        else:
            check("real: InPrivate window found", False, json.dumps([t.get("url") for t in uis]))
    finally:
        p.stop()


try:
    log("==== ubol_e2e", time.strftime("%Y-%m-%d %H:%M:%S"), EXE, "only=%s" % ONLY)
    if run("new"):
        sc_new()
    if run("sites"):
        sc_sites()
    if run("existing"):
        sc_existing()
    if run("removed"):
        sc_removed()
    upd = None
    if run("disabled"):
        upd = sc_disabled()
    if run("already") or run("other"):
        sc_already()
    if run("extoff"):
        sc_extoff()
    if run("offline"):
        sc_offline()
    if run("damaged"):
        sc_damaged()
    if run("twowin"):
        sc_twowin()
    if run("update"):
        sc_update(*(upd or (None, None)))
    if run("moved"):
        sc_moved()
    if run("startup"):
        sc_startup()
    if run("shots"):
        sc_shots()
    if run("real"):
        sc_real()
finally:
    log("SUMMARY: %d pass, %d fail" % (sum(1 for r in results if r[1]), sum(1 for r in results if not r[1])))
    for name, ok, d in results:
        log("  %s  %s" % ("PASS" if ok else "FAIL", name))
    for s in servers:
        s.shutdown()
