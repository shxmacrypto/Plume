# -*- coding: utf-8 -*-
"""Plume Web when things go wrong (engine, processes, data file), and what it keeps: zoom, downloads, folders of
favorites, versions of extensions. The real window, on a copy of the given plume.exe (built with `test-hook`) and a
throwaway LOCALAPPDATA and APPDATA per part (PLUME_SETUP_SANDBOX: nothing of the real PC). Debug port on 127.0.0.1 only,
every other host resolves to nothing, pages and the "store" of extensions are served here. Only processes that descend
from the Plume started here are ended, by process id.
  C  a page's process stops: loaded again once, then a bar; the interface's process; the whole engine; Plume itself
  D  plume.json damaged, held by another program; the vault damaged
  E  an engine that is missing, or that refuses the profile: a question within seconds, nothing lost
  Z  the zoom of a site is found again
  P  a download is paused, goes on, and ends whole
  F  folders of favorites: the bar, the new tab page, a file written and read back
  X  a new version of an extension waits, then replaces the old one at the next start
    python health_e2e.py <plume.exe> [letters]      -> %TEMP%\\plume-health-e2e\\<time>\\result.txt and pictures
"""
import ctypes, http.server, io, json, os, shutil, socket, subprocess, sys, threading, time, traceback, urllib.parse, zipfile, hashlib
from ctypes import wintypes
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "security"))
import cdpws  # noqa: E402

EXE = os.path.abspath(sys.argv[1])
PARTS = sys.argv[2] if len(sys.argv) > 2 else "CDEZPFX"
CDP, P1 = 48260, 48261
ROOT = os.path.join(os.environ["TEMP"], "plume-health-e2e", str(int(time.time())))
os.makedirs(ROOT)
OUT = open(os.path.join(ROOT, "result.txt"), "w", encoding="utf-8")
user32, kernel32 = ctypes.windll.user32, ctypes.windll.kernel32
user32.SendMessageW.argtypes = [wintypes.HWND, wintypes.UINT, ctypes.c_void_p, ctypes.c_void_p]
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


# ---------- what is served ----------
HITS, LOCK = [], threading.Lock()
SLOW = b"plume " * 400000  # 2.4 MB, 300 kB every 0.4 s
STORE = {"ver": "1.0", "perm": '"storage"'}
EXT = "eimadpbcbfnmbkopoojfekhnkhdbieeh"


def crx():
    b = io.BytesIO()
    with zipfile.ZipFile(b, "w") as z:
        z.writestr("manifest.json", '{"manifest_version":3,"name":"Health test","version":"%s","permissions":[%s],"action":{"default_popup":"p.html"}}' % (STORE["ver"], STORE["perm"]))
        z.writestr("p.html", "<p>hello</p>")
    return b"Cr24\x03\x00\x00\x00\x00\x00\x00\x00" + b.getvalue()


class H(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.0"

    def log_message(self, *a):
        pass

    def do_GET(self):
        u = urllib.parse.urlparse(self.path)
        with LOCK:
            HITS.append(self.path)
        kind, extra = "text/html", []
        if u.path == "/store":
            q = urllib.parse.parse_qs(u.query)
            if q.get("response") == ["updatecheck"]:
                body = crx()
                kind = "text/xml"
                body = ('<?xml version="1.0"?><gupdate protocol="2.0"><app appid="%s" status="ok"><updatecheck codebase="x" hash_sha256="%s" size="%d" status="ok" version="%s"/></app></gupdate>'
                        % (EXT, hashlib.sha256(body).hexdigest(), len(body), STORE["ver"])).encode()
            else:
                body, kind = crx(), "application/x-chrome-extension"
        elif u.path == "/slow":
            body, kind = SLOW, "application/octet-stream"
            extra = [("Content-Disposition", 'attachment; filename="health.bin"')]
        else:
            body = ("<!doctype html><meta charset=utf-8><title>Page %s</title><h1>Page %s</h1><p><a id=dl href=/slow>file</a> <a id=dl2 href=/slow target=_blank>file in a tab</a>" % (u.path[1:], u.path[1:])).encode()
        self.send_response(200)
        for k, v in [("Content-Type", kind), ("Content-Length", str(len(body))), ("Cache-Control", "no-store")] + extra:
            self.send_header(k, v)
        self.end_headers()
        try:
            for k in range(0, len(body), 300000):
                self.wfile.write(body[k:k + 300000])
                self.wfile.flush()
                if body is SLOW:
                    time.sleep(1.5)
        except OSError:
            pass


srv = http.server.ThreadingHTTPServer(("127.0.0.1", P1), H)
srv.daemon_threads = True
threading.Thread(target=srv.serve_forever, daemon=True).start()


def url(p, host="127.0.0.1"):
    return "http://%s:%d%s" % (host, P1, p)


def hits(part):
    with LOCK:
        return sum(1 for h in HITS if h.startswith(part))


# ---------- windows and processes ----------
def windows_of(pid, cls=None):
    found = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def each(h, _):
        p, c = wintypes.DWORD(), ctypes.create_unicode_buffer(64)
        user32.GetWindowThreadProcessId(h, ctypes.byref(p))
        user32.GetClassNameW(h, c, 64)
        if p.value == pid and user32.IsWindowVisible(h) and c.value != "Tao Thread Event Target" and (cls is None or c.value == cls):
            found.append(h)
        return True

    user32.EnumWindows(each, 0)
    return found


def children(h):
    out = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def each(c, _):
        b = ctypes.create_unicode_buffer(64)
        user32.GetClassNameW(c, b, 64)
        out.append((b.value, c))
        return True

    user32.EnumChildWindows(h, each, 0)
    return out


def text_of(h):
    b = ctypes.create_unicode_buffer(2048)
    user32.SendMessageW(h, 0x000D, 2048, ctypes.cast(b, ctypes.c_void_p))
    return b.value


def family(pid):
    """(pid, command line) of what descends from `pid`."""
    r = subprocess.run(["powershell", "-NoProfile", "-Command",
                        "Get-CimInstance Win32_Process | ForEach-Object { \"$($_.ProcessId)|$($_.ParentProcessId)|$($_.CommandLine)\" }"], capture_output=True, text=True, errors="replace")
    all_ = [x.split("|", 2) for x in r.stdout.splitlines() if x.count("|") >= 2 and x.split("|")[0].isdigit()]
    out, seen = [], {str(pid)}
    more = True
    while more:
        more = False
        for p, parent, cmd in all_:
            if parent in seen and p not in seen:
                seen.add(p)
                out.append((int(p), cmd))
                more = True
    return out


def end(pid):
    h = kernel32.OpenProcess(1, False, pid)
    ok = bool(h) and kernel32.TerminateProcess(h, 1)
    if h:
        kernel32.CloseHandle(h)
    return ok


def port_free():
    for _ in range(60):
        try:
            socket.create_server(("127.0.0.1", CDP), reuse_port=False).close()
            return
        except OSError:
            time.sleep(1)


CFG = {"onboarded": True, "lang": "en", "name": "Alex", "defAsk": False, "mode": "full", "dlAsk": False, "ab": True, "updates": False, "theme": "dark"}
BM = [{"u": "https://atlas.example/", "t": "Atlas", "f": ""}, {"u": "https://birch.example/", "t": "Birch", "f": ""}]


class Plume:
    """One throwaway profile; `start` may be called again on it."""

    def __init__(self, name, cfg=None, state=None):
        self.root = os.path.join(ROOT, name)
        self.app, self.data = os.path.join(self.root, "app"), os.path.join(self.root, "local", "Plume")
        os.makedirs(self.app)
        os.makedirs(os.path.join(self.data, "extensions"))
        shutil.copy(EXE, os.path.join(self.app, "plume.exe"))
        shutil.copy(os.environ.get("WV2_LOADER") or os.path.join(os.path.dirname(EXE), "WebView2Loader.dll"), self.app)
        self.file = os.path.join(self.data, "plume.json")
        self.write("plume.json", dict({"cfg": dict(CFG, **(cfg or {})), "bookmarks": BM}, **(state or {})))
        self.write(os.path.join("extensions", "ubol.json"), {"done": True, "auto": False})
        self.ui, self.proc = None, None

    def write(self, name, v):
        with open(os.path.join(self.data, name), "w", encoding="utf-8") as f:
            f.write(json.dumps(v))

    def read(self, name="plume.json"):
        try:
            return json.load(open(os.path.join(self.data, name), encoding="utf-8"))
        except (OSError, ValueError):
            return {}

    def run(self, *args, **more):
        port_free()
        rules = "MAP * ~NOTFOUND, EXCLUDE localhost, EXCLUDE 127.0.0.1"
        env = dict(os.environ, LOCALAPPDATA=os.path.join(self.root, "local"), APPDATA=os.path.join(self.root, "roaming"), PLUME_SETUP_SANDBOX="1",
                   PLUME_SUITE_LANG="en", PLUME_UPDATE_FEED=url("/latest.json"), PLUME_EXT_STORE_URL=url("/store"),
                   WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=%d --remote-debugging-address=127.0.0.1 "--host-resolver-rules=%s"' % (CDP, rules))
        env.update(more)
        si = subprocess.STARTUPINFO()
        si.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        si.wShowWindow = 4  # SW_SHOWNOACTIVATE
        self.proc = subprocess.Popen([os.path.join(self.app, "plume.exe"), *args], env=env, startupinfo=si, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        log("  plume pid", self.proc.pid, *args)
        return self

    def start(self, *args, **more):
        self.run(*args, **more)
        time.sleep(14)  # no DevTools call before ~15 s (debug-port trap)
        self.attach()
        return self

    def attach(self, secs=90):
        """The interface, once it answers (again)."""
        end_ = time.time() + secs
        while True:
            try:
                ui = cdpws.session(CDP, "plume.ui", wait=2)
                if ui.eval("typeof send === 'function' && Array.isArray(S.tabs) && S.tabs.length > 0 && !ONB.on && !document.getElementById('splash')?.offsetWidth", timeout=4) is True:
                    self.ui = ui
                    return ui
                ui.close()
            except Exception:
                pass
            if time.time() > end_:
                self.photo("no-answer-%d" % self.proc.pid)
                raise TimeoutError("the interface does not answer; process %s, boxes %s" % (self.proc.poll(), [text_of(h) for h in windows_of(self.proc.pid)]))
            time.sleep(1)

    def js(self, s):
        return self.ui.eval(s)

    def go(self, u, title):
        self.js("send('go', {u: %s})" % json.dumps(u))
        ok = wait_for(lambda: self.js("(S.tabs.find(t=>t.id===S.a)||{}).t") == title, 60)
        if not ok:
            raise TimeoutError("%s never came: %s" % (u, self.js("JSON.stringify([S.tabs, S.a])")))
        time.sleep(1)
        return ok

    def dialog(self, secs=20):
        l = wait_for(lambda: windows_of(self.proc.pid, "#32770"), secs)
        return l[0] if l else None

    def answer(self, h, button):
        user32.PostMessageW(h, 0x0111, button, 0)

    def file_dialog(self, path):
        """Types a path in the Windows box « Open » or « Save as » and accepts."""
        h = self.dialog()
        if not h:
            return False
        time.sleep(1)
        edits = [c for n, c in children(h) if n == "Edit" and user32.IsWindowVisible(c)]
        b = ctypes.create_unicode_buffer(path)
        user32.SendMessageW(edits[0], 0x000C, 0, ctypes.cast(b, ctypes.c_void_p))
        time.sleep(0.4)
        self.answer(h, 1)
        return bool(wait_for(lambda: not windows_of(self.proc.pid, "#32770"), 10))

    def quit(self):
        if not self.proc or self.proc.poll() is not None:
            return
        try:
            self.ui.eval("send('quit')", timeout=5)
        except Exception:
            pass
        try:
            self.proc.wait(15)
        except subprocess.TimeoutExpired:
            for h in windows_of(self.proc.pid):
                user32.PostMessageW(h, 0x0010, 0, 0)
            try:
                self.proc.wait(15)
            except subprocess.TimeoutExpired:
                log("  (ended by force)")
                subprocess.run(["taskkill", "/PID", str(self.proc.pid), "/T", "/F"], capture_output=True)
        if self.ui:
            self.ui.close()
        time.sleep(1)

    def photo(self, name):
        """The whole window, pages included, even behind other windows."""
        try:
            from PIL import Image
        except ImportError:
            return
        size = lambda w: (lambda r: (user32.GetWindowRect(w, ctypes.byref(r)), (r.right - r.left, r.bottom - r.top))[1])(wintypes.RECT())
        wins = windows_of(self.proc.pid)
        if not wins:
            return
        gdi, h = ctypes.windll.gdi32, max(wins, key=lambda w: size(w)[0] * size(w)[1])
        w, t = size(h)
        dc = user32.GetDC(0)
        mem, bmp = gdi.CreateCompatibleDC(dc), gdi.CreateCompatibleBitmap(dc, w, t)
        gdi.SelectObject(mem, bmp)
        user32.PrintWindow(h, mem, 2)
        head = (ctypes.c_int32 * 10)(40, w, -t, 1 | 32 << 16)
        buf = ctypes.create_string_buffer(w * t * 4)
        gdi.GetDIBits(mem, bmp, 0, t, buf, head, 0)
        Image.frombuffer("RGB", (w, t), buf, "raw", "BGRX", 0, 1).save(os.path.join(ROOT, name + ".png"))
        gdi.DeleteObject(bmp), gdi.DeleteDC(mem), user32.ReleaseDC(0, dc)


def crash(part):
    """Chromium's own way to end the process of a page, by its address; tried again until it is really gone."""
    for _ in range(4):
        s = cdpws.session(CDP, part, wait=20)
        try:
            s.call("Inspector.enable")
            s.call("Page.crash", timeout=3)
            if any(e["method"] == "Inspector.targetCrashed" for e in s.events):
                return  # (the page loaded again may give the answer)
        except Exception:
            return  # no answer, or cut: the process is gone
        finally:
            s.close()
        time.sleep(1)


BARS = "(S.bar||{}).k||''"


def part_c():
    p = Plume("crash").start()
    try:
        check("C honest: no bar at a normal start", p.js("document.querySelectorAll('[data-bar]').length") == 0, p.js(BARS))
        p.go(url("/one"), "Page one")
        p.js("send('new')")
        time.sleep(1)
        p.go(url("/two"), "Page two")
        n = hits("/two")
        crash("/two")
        check("C1 the page on screen comes back by itself", wait_for(lambda: hits("/two") == n + 1 and cdpws.session(CDP, "/two", wait=1).eval("document.title", 3) == "Page two", 20), "asked %d %s" % (hits("/two") - n, p.js("JSON.stringify([S.a, S.tabs.map(t=>[t.id,t.u,t.l]), S.info])")))
        time.sleep(1)
        crash("/two")
        check("C2 a second time in the same minute: a bar offers it", wait_for(lambda: p.js("$('info').textContent.includes('stopped working')"), 15) and hits("/two") == n + 1, p.js("$('info').textContent"))
        p.photo("c2-page-stopped")
        p.js("document.querySelector('#info [data-info]').click()")
        check("C2 its button loads the page", wait_for(lambda: hits("/two") == n + 2, 15))
        tabs = "JSON.stringify(S.tabs.map(t=>t.u))"
        before = p.js(tabs)
        crash("plume.ui")
        time.sleep(1)
        p.attach()
        check("C3 the interface comes back with every tab", p.js(tabs) == before, p.js(tabs))
        fam = family(p.proc.pid)
        gpu = [q for q, c in fam if "--type=gpu-process" in c]
        ok = bool(gpu) and end(gpu[0])
        time.sleep(3)
        check("C4 the graphics process ended: the window goes on", ok and p.js("1+1") == 2)
        browser = [q for q, c in fam if "msedgewebview2" in c.lower() and "--type=" not in c]
        ok = len(browser) >= 1 and end(browser[0])
        time.sleep(4)
        p.attach(90)
        check("C5 the whole engine ended: Plume goes on, every tab is there", ok and p.proc.poll() is None and p.js(tabs) == before, "%s %s" % (browser, p.js(tabs)))
        check("C5 the person is told", wait_for(lambda: "engine" in (p.js(BARS) or ""), 10), p.js(BARS))
        check("C5 the page on screen is loaded", wait_for(lambda: cdpws.session(CDP, "/two", wait=1).eval("document.title", 3) == "Page two", 20))
        p.photo("c5-engine-again")
        # Plume itself: two windows, a group, a tab in another space
        p.js("send('window')")
        time.sleep(5)
        want = sorted(json.loads(before))
        seen = lambda: sorted(t["u"] for w in [p.read()] for t in w.get("session", []) + [x for v in w.get("windows", []) for x in v.get("session", [])] if t.get("u"))
        check("C6 the tabs are on the disk without closing", wait_for(lambda: seen() == want, 15), str(seen()))
        for q, _ in [(p.proc.pid, "")] + family(p.proc.pid):
            end(q)
        time.sleep(3)
        p.start()
        check("C6 Plume ended by force: the tabs are back", p.js(tabs) == before, p.js(tabs))
        check("C6 and it says so", "crash" in (p.js(BARS) or ""), p.js(BARS))
        p.photo("c6-after-a-crash")
        p.js("document.querySelector('[data-bar]').click()")
        check("C6 the bar goes", wait_for(lambda: p.js(BARS) == "", 5))
        p.quit()
        check("C7 a good end leaves no mark", not os.path.exists(os.path.join(p.data, "plume.open")))
        # tabs not restored at the start: offered
        d = p.read()
        d["cfg"]["restore"] = False
        p.write("plume.json", d)
        open(os.path.join(p.data, "plume.open"), "w").write("0")
        p.start()
        check("C8 without « reopen the tabs »: they are offered", "lost" in (p.js(BARS) or "") and p.js("S.tabs.length") == 1, "%s %s" % (p.js(BARS), p.js(tabs)))
        p.photo("c8-offered")
        p.js("document.querySelector('[data-bar=go]').click()")
        check("C8 one click brings them back", wait_for(lambda: p.js(tabs) == before, 10), p.js(tabs))
    finally:
        p.quit()


def part_d():
    p = Plume("damaged").start()
    p.js("send('bm-add', {u: 'https://cedar.example/', t: 'Cedar'})")
    time.sleep(2)
    p.quit()
    good = p.read()
    try:
        check("D honest: saved", [b["t"] for b in good.get("bookmarks", [])] == ["Atlas", "Birch", "Cedar"])
        shutil.copy(p.file, os.path.join(p.data, "plume.bak"))
        raw = open(p.file, encoding="utf-8").read()
        open(p.file, "w", encoding="utf-8").write(raw[:len(raw) // 2])
        p.start()
        check("D1 half a file: the copy is used, and it says so", p.js("S.bm.length") == 3 and "backup" in (p.js(BARS) or ""), p.js(BARS))
        check("D1 the damaged file is kept", os.path.exists(os.path.join(p.data, "plume.broken.json")))
        p.photo("d1-copy-used")
        p.quit()
        # held: another program has it open without sharing it
        h = kernel32.CreateFileW(p.file, 0xC0000000, 0, None, 3, 0, None)
        p.run()
        box = p.dialog(40)
        words = " ".join(text_of(c) for n, c in children(box) if n == "Static") if box else ""
        check("D2 held by another program: a question instead of an empty browser", "plume.json" in words, words[:90])
        p.answer(box, 11)  # Continue
        time.sleep(14)
        p.attach()
        p.js("send('bm-add', {u: 'https://lost.example/', t: 'Not kept'})")
        time.sleep(2)
        bars = p.js(BARS)
        kernel32.CloseHandle(h)
        p.quit()
        check("D2 continued without it: told, and the file is as it was", "held" in (bars or "") and [b["t"] for b in p.read().get("bookmarks", [])] == ["Atlas", "Birch", "Cedar"], bars)
    finally:
        p.quit()


def part_e():
    empty = os.path.join(ROOT, "no-engine")
    os.makedirs(empty)
    p = Plume("engine")
    before = open(p.file, encoding="utf-8").read()
    try:
        for name, more, word in [("E1 no engine on the PC", {"WEBVIEW2_BROWSER_EXECUTABLE_FOLDER": empty}, "missing"), ("E2 the engine refuses the profile", {}, "could not start")]:
            if name.startswith("E2"):
                shutil.rmtree(os.path.join(p.data, "EBWebView"), ignore_errors=True)
                open(os.path.join(p.data, "EBWebView"), "w").write("not a folder")
            t0 = time.time()
            p.run(**more)
            box = p.dialog(60)
            words = " ".join(text_of(c) for n, c in children(box) if n == "Static") if box else ""
            check(name + ": a question, not a window that never comes", word in words, "%.0f s: %s … %s" % (time.time() - t0, words[:60], words[-12:]))
            if box:
                p.answer(box, 2)  # Cancel
            try:
                p.proc.wait(20)
                gone = True
            except subprocess.TimeoutExpired:
                gone = False
            check(name + ": it closes, the data as it was", gone and json.loads(open(p.file, encoding="utf-8").read())["bookmarks"] == json.loads(before)["bookmarks"])
            p.quit()
        # the reason goes away while the question is there: « Try again » is enough
        p.run()
        box = p.dialog(60)
        os.remove(os.path.join(p.data, "EBWebView"))
        p.answer(box, 4)
        time.sleep(12)
        p.attach()
        check("E3 tried again once the reason is gone: the window comes", p.js("S.bm.length") == 2)
        p.quit()
    finally:
        p.quit()


def part_z():
    p = Plume("zoom").start()
    ratio = lambda part: cdpws.session(CDP, part, wait=20).eval("Math.round(devicePixelRatio*100)")
    try:
        p.go(url("/a"), "Page a")
        base = ratio("/a")
        p.js("send('zoom', {d: 1})")
        p.js("send('zoom', {d: 1})")
        big = wait_for(lambda: (lambda r: r if r > base else None)(ratio("/a")), 8)
        p.go(url("/b", "localhost"), "Page b")
        other = ratio("/b")
        p.go(url("/c"), "Page c")
        check("Z1 the zoom belongs to the site", big and other == base and wait_for(lambda: ratio("/c") == big, 8), "%s %s %s" % (base, big, other))
        p.js("send('new')")
        time.sleep(1)
        p.go(url("/d"), "Page d")
        check("Z2 in another tab too", wait_for(lambda: ratio("/d") == big, 8), ratio("/d"))
        time.sleep(2)
        p.quit()
        p.start()
        check("Z3 and after a restart", wait_for(lambda: ratio("/d") == big, 20))
        p.js("send('zoom', {d: 0})")
        check("Z4 Ctrl 0 gives it back", wait_for(lambda: ratio("/d") == base, 8) and wait_for(lambda: not p.read().get("cfg", {}).get("zooms"), 8), str(p.read().get("cfg", {}).get("zooms")))
    finally:
        p.quit()


def part_p():
    p = Plume("downloads", {"theme": "light"}).start()
    try:
        p.go(url("/files"), "Page files")
        pg = cdpws.session(CDP, "/files")
        def click(sel):
            # by Windows, on the page's own window: the engine questions a second download that no real click asked for
            x, y, w, h = json.loads(pg.eval("(() => { const r = document.querySelector('%s').getBoundingClientRect(), d = devicePixelRatio; return JSON.stringify([r.x + 5, r.y + 5, innerWidth, innerHeight].map((v) => Math.round(v * d))) })()" % sel))
            for n, c in children(windows_of(p.proc.pid)[0]):
                b = wintypes.RECT()
                user32.GetClientRect(c, ctypes.byref(b))
                if n == "Chrome_RenderWidgetHostHWND" and abs(b.right - w) < 4 and abs(b.bottom - h) < 4:
                    for m, k in [(0x0200, 0), (0x0201, 1), (0x0202, 0)]:
                        user32.PostMessageW(c, m, k, x | y << 16)
            return wait_for(lambda: p.js("DLS.length===1 && DLS[0].state === 'run' && DLS[0].recv > 300000"), 15)

        click("#dl")
        p.js("send('dl-pause', {id: DLS[0].id})")
        paused = wait_for(lambda: p.js("DLS[0].paused === true && DLS[0].state === 'run'"), 6)
        a = p.js("DLS[0].recv")
        p.js("setMode('dl')")
        time.sleep(4)
        b = p.js("DLS[0].recv")
        p.photo("p-paused")
        check("P1 paused: nothing more comes", paused and b == a < len(SLOW), "%s -> %s %s" % (a, b, p.js("document.querySelector('.dlr .meta span').textContent")))
        p.js("document.querySelector('[data-dl=go]')?.click()")
        ok = wait_for(lambda: p.js("DLS.length===1 && DLS[0].state === 'done'"), 30)
        f = p.js("DLS[0].path")
        check("P2 it goes on and ends whole", ok and open(f, "rb").read() == SLOW, p.js("JSON.stringify(DLS)")[:300])
        rm = "send('dl-rm', {id: DLS[0].id}); setMode(null)"
        p.js(rm)
        time.sleep(1)
        click("#dl")
        p.js("send('dl-pause', {id: DLS[0].id})")
        time.sleep(1)
        p.js("send('dl-cancel', {id: DLS[0].id})")
        check("P3 cancelled while paused: it ends", wait_for(lambda: p.js("DLS.length===1 && DLS[0].state === 'fail'"), 8), p.js("JSON.stringify(DLS)")[:200])
        p.js(rm)
        time.sleep(1)
        # a file opened in a new tab: the engine gives no way to pause it
        started = click("#dl2")
        p.js("setMode('dl')")
        check("P4 a file opened in a new tab: Cancel, and no Pause that does nothing", started and p.js("!!document.querySelector('[data-dl=cancel]') && !document.querySelector('[data-dl=pause]')"))
        p.photo("p-new-tab")
        pg.close()
    finally:
        p.quit()


def part_f():
    p = Plume("folders", {"bmbar": True}).start()
    names = lambda: [(b["t"], b.get("d", "")) for b in p.read().get("bookmarks", [])]
    try:
        for t, d in [("Cedar", "Trees"), ("Dahlia", "Flowers"), ("Elm", "Trees")]:
            p.js("send('bm-add', {u: %s, t: '%s', d: '%s'})" % (json.dumps(url("/" + t.lower())), t, d))
        want = [("Atlas", ""), ("Birch", ""), ("Cedar", "Trees"), ("Elm", "Trees"), ("Dahlia", "Flowers")]
        check("F1 a folder keeps its favorites together", wait_for(lambda: names() == want, 8), names())
        check("F1 one button in the bar, one tile on the page", p.js("document.querySelectorAll('.bmf').length") == 2 and p.js("document.querySelectorAll('.tile[data-fold]').length") == 2)
        p.photo("f1-page-and-bar")
        p.js("document.querySelector('.bmf').click()")
        time.sleep(0.6)
        check("F2 it opens on its favorites", p.js("[...document.querySelectorAll('.bfr .tt')].map(x=>x.textContent).join()") == "Cedar,Elm")
        p.photo("f2-open")
        p.js("document.querySelectorAll('.bfr')[1].click()")
        check("F2 a favorite of the folder opens", wait_for(lambda: p.js("(S.tabs.find(t=>t.id===S.a)||{}).t") == "Page elm", 20))
        p.js("send('new')")
        time.sleep(1.5)
        p.js("foldEdit('Trees')")
        time.sleep(0.6)
        p.js("$('bfn').value='Big trees'; $('bff').requestSubmit()")
        check("F3 renamed", wait_for(lambda: names()[2] == ("Cedar", "Big trees"), 6), names())
        p.js("tileEdit(0)")
        time.sleep(0.6)
        p.photo("f3-edit")
        p.js("$('tld').value='Big trees'; $('tlf').requestSubmit()")
        check("F3 a favorite moved into it by its form", wait_for(lambda: names()[0] == ("Atlas", "Big trees") and names()[1][1] == "Big trees", 6), names())
        full = names()
        p.js("foldDel('Big trees')")
        wait_for(lambda: len(names()) == 2, 6)
        p.js("document.querySelector('#toast .mini').click()")
        check("F4 removed, then back with Undo", wait_for(lambda: names() == full, 6), names())
        f = os.path.join(ROOT, "favorites.html")
        p.js("send('bm-export')")
        check("F5 written in a file", p.file_dialog(f) and wait_for(lambda: open(f, encoding="utf-8").read().count("<A HREF=") == 5, 6))
        p.js("send('bm-del', {l: S.bm.map(b=>b.u)})")
        gone = wait_for(lambda: names() == [], 6) is not None and names() == []
        p.js("SET.sec='import'; setMode('set')")
        time.sleep(1.5)
        p.js("send('bm-import')")
        p.file_dialog(f)
        check("F5 read back with its folders", gone and wait_for(lambda: names() == full, 8), names())
        time.sleep(1)
        p.photo("f5-import")
        p.js("send('set', {k: 'lang', v: 'de'}); send('set', {k: 'theme', v: 'light'})")
        time.sleep(2)
        p.photo("f6-import-german-light")
        p.js("setMode(null)")
        time.sleep(1)
        p.photo("f7-page-light")
    finally:
        p.quit()


def part_x():
    p = Plume("extensions").start()
    ver = lambda d=EXT: p.read(os.path.join("extensions", d, "manifest.json")).get("version")
    try:
        p.js("send('ext-install', {id: '%s'})" % EXT)
        wait_for(lambda: p.js("$('info').textContent.includes('Health test')"), 20)
        p.js("document.querySelector('#info [data-info=ext-ok]').click()")
        check("X1 honest: version 1.0 is installed", wait_for(lambda: p.js("(S.exts||[]).some(e=>e.name==='Health test')"), 20) and ver() == "1.0", ver())
        p.js("SET.sec='ext'; setMode('set')")
        time.sleep(1)
        p.js("document.querySelector('[data-sa=ext-check]').click()")
        check("X2 nothing new: it says so", wait_for(lambda: p.js("document.querySelector('.set').textContent.includes('up to date')"), 10))
        STORE["ver"] = "1.1"
        p.js("document.querySelector('[data-sa=ext-check]').click()")
        check("X3 a new version waits, the installed one still runs", wait_for(lambda: ver(EXT + ".next") == "1.1", 15) and ver() == "1.0")
        time.sleep(1)
        p.photo("x3-ready")
        p.quit()
        p.start()
        check("X4 it is in place at the next start, still on", ver() == "1.1" and wait_for(lambda: p.js("(S.exts||[]).some(e=>e.name==='Health test')"), 10) and not os.path.exists(os.path.join(p.data, "extensions", EXT + ".next")), ver())
        STORE.update(ver="1.2", perm='"storage","tabs"')
        p.js("SET.sec='ext'; setMode('set')")
        time.sleep(1)
        p.js("document.querySelector('[data-sa=ext-check]').click()")
        check("X5 one that asks for more waits for the person", wait_for(lambda: p.js("document.querySelector('.set').textContent.includes('more permissions')"), 15) and ver() == "1.1" and ver(EXT + ".next") is None)
        p.photo("x5-more-permissions")
    finally:
        p.quit()


for letter, fn in zip("CDEZPFX", (part_c, part_d, part_e, part_z, part_p, part_f, part_x)):
    if letter in PARTS:
        log("==", letter)
        try:
            fn()
        except Exception:
            check(letter + " ran to its end", False, traceback.format_exc()[-700:])

log("RESULT %d/%d passed" % (sum(1 for r in results if r[1]), len(results)))
OUT.close()
srv.shutdown()
