# -*- coding: utf-8 -*-
"""Plume Web: what the person asked to forget, to save or to switch off is done, everywhere and only then. The real window, on a
copy of the given plume.exe (WebView2Loader.dll next to it) and a throwaway profile for each part, debug port on 127.0.0.1 only;
the made-up hosts *.shop.example are this script, every other host resolves to nothing. Only the processes started here are ended.
  W  clear on exit: the storage of a www. address, also after a bad end; the list of sites leaves the disk
  V  vault: a login that waits in the bar is written only by a click on Save; a filled password is not proposed again
  E  an extension switched off or removed stops in the containers too (needs a `test-hook` build)
  S  split screen: choosing the other half leaves the video of the first one in its page
  D  a download from the peek of a private window is listed in private windows only
    python guard_e2e.py <plume.exe> [letters]      -> %TEMP%\\plume-guard-e2e\\<time>\\result.txt
"""
import ctypes, http.server, io, json, os, shutil, subprocess, sys, threading, time, urllib.parse, zipfile
from ctypes import wintypes
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import cdpws  # noqa: E402

EXE = os.path.abspath(sys.argv[1])
PARTS = sys.argv[2] if len(sys.argv) > 2 else "WVESD"
CDP, P1 = 48270, 48271
ROOT = os.path.join(os.environ["TEMP"], "plume-guard-e2e", str(int(time.time())))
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


# ---------- what is served ----------
EXT = "eimadpbcbfnmbkopoojfekhnkhdbieeh"
FORM = "<form onsubmit='return false'>%s<input id=p type=password style='display:block;width:300px;height:40px'><button id=b style='width:200px;height:40px'>Sign in</button></form>"
VIDEO = ("<canvas id=c width=320 height=240></canvas><video id=v muted playsinline width=640 height=480></video><script>"
         "const x=c.getContext('2d');setInterval(()=>{x.fillStyle='#'+Math.floor(Math.random()*4096).toString(16).padStart(3,'0');x.fillRect(0,0,320,240)},100);"
         "v.srcObject=c.captureStream(10);v.play()</script>")
BODY = {
    "/login": FORM % "<input id=u type=text name=username autocomplete=username style='display:block;width:300px;height:40px'>",
    "/login2": FORM % "",
    "/video": VIDEO,
    "/peeklink": "<a id=a href='/dlpage' style='display:block;width:300px;height:60px'>peek</a>",
    "/dlpage": "<a id=d href='/file' style='display:block;width:300px;height:60px'>file</a>",
}


def crx():
    b = io.BytesIO()
    with zipfile.ZipFile(b, "w") as z:
        z.writestr("manifest.json", json.dumps({"manifest_version": 3, "name": "Guard test", "version": "1.0",
                                                "content_scripts": [{"matches": ["http://*/*"], "js": ["m.js"], "run_at": "document_start"}]}))
        z.writestr("m.js", "document.documentElement.setAttribute('data-mark','1')")
    return b"Cr24\x03\x00\x00\x00\x00\x00\x00\x00" + b.getvalue()


class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_GET(self):
        u = urllib.parse.urlparse(self.path)
        kind, extra = "text/html", []
        if u.path == "/store":
            body, kind = crx(), "application/x-chrome-extension"
        elif u.path == "/file":
            body, kind = b"plume", "application/octet-stream"
            extra = [("Content-Disposition", 'attachment; filename="guard-private.bin"')]
        else:
            body = ("<!doctype html><meta charset=utf-8><title>%s</title><h1>%s</h1>%s" % (u.path[1:], u.path[1:], BODY.get(u.path, ""))).encode()
        self.send_response(200)
        for k, v in [("Content-Type", kind), ("Content-Length", str(len(body))), ("Cache-Control", "no-store")] + extra:
            self.send_header(k, v)
        self.end_headers()
        self.wfile.write(body)


srv = http.server.ThreadingHTTPServer(("127.0.0.1", P1), H)
srv.daemon_threads = True
threading.Thread(target=srv.serve_forever, daemon=True).start()


def url(p, host="127.0.0.1"):
    return "http://%s:%d%s" % (host, P1, p)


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


CFG = {"onboarded": True, "lang": "en", "defAsk": False, "mode": "full", "dlAsk": False, "updates": False, "restore": False, "hibp": False}


class Plume:
    """One throwaway profile; `start` may be called again on it."""

    def __init__(self, name, **cfg):
        self.root = os.path.join(ROOT, name)
        self.app, self.data = os.path.join(self.root, "app"), os.path.join(self.root, "local", "Plume")
        os.makedirs(self.app)
        os.makedirs(os.path.join(self.data, "extensions"))
        shutil.copy(EXE, os.path.join(self.app, "plume.exe"))
        shutil.copy(os.environ.get("WV2_LOADER") or os.path.join(os.path.dirname(EXE), "WebView2Loader.dll"), self.app)
        self.write("plume.json", {"cfg": dict(CFG, **cfg)})
        self.write(os.path.join("extensions", "ubol.json"), {"done": True, "auto": False})

    def path(self, name):
        return os.path.join(self.data, name)

    def write(self, name, v):
        with open(self.path(name), "w", encoding="utf-8") as f:
            f.write(json.dumps(v))

    def start(self):
        rules = "MAP *.shop.example 127.0.0.1, MAP shop.example 127.0.0.1, MAP * ~NOTFOUND, EXCLUDE localhost, EXCLUDE 127.0.0.1"
        env = dict(os.environ, LOCALAPPDATA=os.path.join(self.root, "local"), APPDATA=os.path.join(self.root, "roaming"), PLUME_SETUP_SANDBOX="1",
                   PLUME_SUITE_LANG="en", PLUME_UPDATE_FEED=url("/latest.json"), PLUME_EXT_STORE_URL=url("/store"),
                   WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=%d --remote-debugging-address=127.0.0.1 --disable-renderer-backgrounding --disable-backgrounding-occluded-windows "--host-resolver-rules=%s"' % (CDP, rules))
        si = subprocess.STARTUPINFO()
        si.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        si.wShowWindow = 4  # SW_SHOWNOACTIVATE
        self.proc = subprocess.Popen([os.path.join(self.app, "plume.exe")], env=env, startupinfo=si, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        log("  plume pid", self.proc.pid)
        time.sleep(16)  # no DevTools call before ~15 s (debug-port trap)
        self.ui = cdpws.session(CDP, "plume.ui", wait=60)
        assert wait_for(lambda: self.js("typeof send === 'function' && Array.isArray(S.tabs) && S.tabs.length > 0") is True, 60), "no interface"
        return self

    def js(self, s):
        return self.ui.eval(s)

    def go(self, u, ui=None):
        ui, title = ui or self.ui, urllib.parse.urlparse(u).path[1:]
        ui.eval("send('go', {u: %s})" % json.dumps(u))
        assert wait_for(lambda: ui.eval("(S.tabs.find(t=>t.id===S.a)||{}).t") == title, 90), "%s never came" % u
        time.sleep(1)

    def new(self, u, cont=0):
        self.js("send('cont-new', {cn: %d})" % cont if cont else "send('new')")
        time.sleep(1)
        self.go(u)
        return self.js("S.a")

    def quit(self):
        try:
            self.ui.eval("send('quit')", timeout=5)
        except Exception:
            pass
        try:
            self.proc.wait(20)
        except subprocess.TimeoutExpired:
            for h in windows_of(self.proc.pid):
                user32.PostMessageW(h, 0x0010, 0, 0)
            try:
                self.proc.wait(20)
            except subprocess.TimeoutExpired:
                self.kill()
        time.sleep(3)  # WebView2's own processes end after Plume

    def kill(self):
        subprocess.run(["taskkill", "/PID", str(self.proc.pid), "/T", "/F"], capture_output=True, creationflags=0x08000000)
        time.sleep(3)


def click(s, sel, modifiers=0):
    r = s.eval("(()=>{const b=document.querySelector(%s).getBoundingClientRect();return [b.left+b.width/2,b.top+b.height/2]})()" % json.dumps(sel))
    for ty in ("mousePressed", "mouseReleased"):
        s.call("Input.dispatchMouseEvent", {"type": ty, "x": r[0], "y": r[1], "button": "left", "clickCount": 1, "modifiers": modifiers})
    time.sleep(0.6)


def on_page(part, js):
    s = cdpws.session(CDP, part)
    try:
        return s.eval(js)
    finally:
        s.close()


# ---------- W ----------
def part_w():
    p = Plume("clear", clearExit=True, clearWhen="exit", clrCookies=True, clrStorage=True, clearKeep=[]).start()
    www = "www.shop.example"
    sites = p.path("clear-sites.json")

    def leave_data():
        p.go(url("/set", www))
        on_page("/set", "localStorage.x='1'; new Promise(r=>{const q=indexedDB.open('d',1);q.onsuccess=()=>{q.result.close();r(1)}})")
        p.go(url("/away"))
        p.go(url("/look", www))
        ok = on_page("/look", "localStorage.x") == "1"
        p.go(url("/away"))
        return ok

    def look():
        p.go(url("/look", www))
        r = on_page("/look", "(async()=>JSON.stringify([localStorage.x||null,(await indexedDB.databases()).length]))()")
        p.go(url("/away"))
        return r

    ok = leave_data()
    check("W0 honest: the site keeps its data while Plume runs", ok)
    p.quit()
    check("W1 the list of sites is gone from the disk once cleared", not os.path.exists(sites) and not os.path.exists(p.path("clear-pending.json")))
    p.start()
    r = look()
    check("W2 the storage of a www. address is empty after closing", r == "[null,0]", r)
    leave_data()
    time.sleep(12)  # (the engine writes the storage of pages a little later)
    listed = open(sites, encoding="utf-8").read() if os.path.exists(sites) else ""
    check("W3 the site is written down while Plume runs", "%s:%d" % (www, P1) in listed, listed)
    p.kill()
    p.start()
    r = look()
    check("W4 the same after a bad end, without its tabs", r == "[null,0]", r)
    p.js("send('set', {k:'clearExit', v:false})")
    check("W5 switched off: no list of sites on the disk", wait_for(lambda: not os.path.exists(sites)))
    p.quit()


# ---------- V ----------
def part_v():
    p = Plume("vault").start()
    host, site = "www.shop.example", "http://shop.example:%d" % P1
    p.js("window.__r={}; (o=>{window.R=(i,x)=>{__r[i]=x;o(i,x)}})(window.R)")

    def saved():
        p.js("window.__r={}; SET.P=[]; send('vault-list')")
        time.sleep(0.5)
        p.js("SET.P.forEach(({i,o,u,s})=>send('vault-reveal',{i,o,u,s}))")
        time.sleep(1)
        return p.js("JSON.stringify([S.vault.n, __r[0]||null, __r[1]||null])")

    def type_in(path, pw, name=None):
        p.go(url(path, host))
        s = cdpws.session(CDP, path)
        if name:
            click(s, "#u")
            s.eval("u.value=''")
            s.call("Input.insertText", {"text": name})
        click(s, "#p")
        time.sleep(1)  # (Plume may fill it)
        s.eval("p.focus(); p.value=''")
        s.call("Input.insertText", {"text": pw})
        click(s, "#b")
        s.close()
        time.sleep(1)

    bar = lambda: p.js("JSON.stringify(S.info||null)")
    lock, unlock = "send('vault-lock')", "send('vault-unlock',{pw:'master password 1'})"
    p.js("send('vault-create',{pw:'master password 1'})")
    wait_for(lambda: p.js("S.vault.unlocked"))
    p.js("send('vault-add',{o:%s,u:'alice',p:'good'})" % json.dumps(site))
    wait_for(lambda: p.js("S.vault.n") == 1)
    check("V0 honest: one login", saved() == '[1,"good",null]', saved())
    p.js(lock)
    type_in("/login", "bad", "alice")
    b = bar()
    check("V1 honest: vault locked, the bar proposes to save", '"save"' in b and '"upd":false' in b, b)
    p.js(unlock)
    wait_for(lambda: p.js("S.vault.unlocked"))
    time.sleep(1)
    b, s = bar(), saved()
    check("V2 opened without a click on Save: the saved password stays", s == '[1,"good",null]', s)
    check("V3 and the bar now proposes an update", '"save"' in b and '"upd":true' in b, b)
    p.js("document.querySelector('#info [data-info=save]').click()")
    time.sleep(1)
    check("V4 a click on it updates", saved() == '[1,"bad",null]', saved())
    p.js(lock)
    type_in("/login", "bad2", "alice")
    p.js("document.querySelector('#info [data-info=save]').click()")
    wait_for(lambda: p.js("!!$('ulp')"))
    time.sleep(0.5)
    p.js("$('ulp').value='master password 1'; $('ulb').click()")
    wait_for(lambda: p.js("S.vault.unlocked"))
    time.sleep(1)
    check("V5 Save, then the vault is opened for it: written once", saved() == '[1,"bad2",null]', saved())
    p.js("setMode(null)")
    p.js(lock)
    type_in("/login", "bad3", "alice")
    p.js("document.querySelector('#info [data-info=save]').click()")
    wait_for(lambda: p.js("!!$('ulp')"))
    p.js("document.querySelector('.modal [data-m=close-ov]').click()")
    time.sleep(0.5)
    p.js(unlock)
    wait_for(lambda: p.js("S.vault.unlocked"))
    time.sleep(1)
    check("V6 Save, cancelled, vault opened later for something else: not written", saved() == '[1,"bad2",null]', saved())
    p.js("send('info', {a:'x'})")  # (the bar of that login is closed)
    # a page that asks only for the password
    p.go(url("/login2", host))
    s = cdpws.session(CDP, "/login2")
    click(s, "#p")
    filled = wait_for(lambda: s.eval("p.value") == "bad2")
    click(s, "#b")
    s.close()
    time.sleep(1)
    b = bar()
    check("V7 the password alone: filled, and not proposed again", filled and '"save"' not in b, "%s %s" % (filled, b))
    type_in("/login2", "new one")
    b = bar()
    check("V8 another password there: an update of the only login of the site", '"u":"alice"' in b and '"upd":true' in b, b)
    p.js("document.querySelector('#info [data-info=save]').click()")
    time.sleep(1)
    check("V9 it replaces the old one, no second login", saved() == '[1,"new one",null]', saved())
    p.quit()


# ---------- E ----------
def part_e():
    p = Plume("extension", ext=True, containers=True, contList=[{"id": 1, "name": "Work", "color": "blue"}]).start()
    marked = lambda path: on_page(path, "document.documentElement.getAttribute('data-mark')") == "1"
    ext = lambda: p.js("JSON.stringify((S.exts||[]).map(e=>e.name))")
    p.js("send('ext-install', {id: '%s'})" % EXT)
    wait_for(lambda: p.js("$('info').textContent.includes('Guard test')"), 20)
    p.js("document.querySelector('#info [data-info=ext-ok]').click()")
    wait_for(lambda: "Guard" in ext(), 20)
    p.new(url("/n1"))
    p.new(url("/c1"), 1)
    time.sleep(2)
    p.go(url("/c2"))
    check("E1 honest: it runs in a normal tab and in a container", marked("/n1") and marked("/c2"), "%s %s" % (marked("/n1"), marked("/c2")))
    eid = p.js("S.exts[0].id")
    turn = lambda on: (p.js("send('ext-toggle', {id: '%s', on: %s})" % (eid, on)), time.sleep(3))
    turn("false")
    p.go(url("/c3"))
    check("E2 switched off: not in the open container any more", not marked("/c3"))
    turn("true")
    p.go(url("/c4"))
    check("E3 switched on again: back in the container", marked("/c4"))
    turn("false")
    p.quit()
    p.start()
    p.new(url("/n5"))
    p.new(url("/c5"), 1)
    time.sleep(2)
    p.go(url("/c6"))
    check("E4 off, after a restart: neither in a normal tab nor in a container", not marked("/n5") and not marked("/c6"), "%s %s" % (marked("/n5"), marked("/c6")))
    turn("true")
    p.go(url("/c7"))
    check("E5 on again", marked("/c7"))
    p.js("send('ext-remove', {id: '%s'})" % eid)
    time.sleep(4)
    p.go(url("/c8"))
    check("E6 removed: gone from the container", not marked("/c8"))
    p.quit()
    p.start()
    p.new(url("/c9"), 1)
    time.sleep(2)
    p.go(url("/c10"))
    check("E7 and still gone after a restart", not marked("/c10"))
    p.quit()


# ---------- S ----------
def part_s():
    p = Plume("split", split=True, autoPip=True, pipSound=False).start()
    b = p.new(url("/right"))
    a = p.new(url("/video"))
    s = cdpws.session(CDP, "/video")
    out, seen = "!!document.pictureInPictureElement", "document.visibilityState"
    wait_for(lambda: s.eval("!v.paused && v.readyState>2"))
    p.js("send('split-with', {id: %d})" % b)
    time.sleep(1)
    p.js("send('act', {id: %d})" % b)
    time.sleep(2)
    check("S1 the other half is chosen: the video stays in its page, which stays shown",
          p.js("S.a") == b and p.js("!!S.split") and s.eval(out) is False and s.eval(seen) == "visible", "%s %s %s" % (p.js("JSON.stringify([S.a,S.split])"), s.eval(out), s.eval(seen)))
    p.js("send('act', {id: %d})" % a)
    time.sleep(1)
    p.js("send('split-close')")
    time.sleep(1)
    p.js("send('act', {id: %d})" % b)
    time.sleep(2)
    check("S2 honest: without split screen the video leaves its tab", s.eval(out) is True, s.eval(out))
    s.close()
    p.quit()


# ---------- D ----------
def part_d():
    p = Plume("private", peek=True, peekTrigger="shift").start()
    dl = os.path.join(p.root, "local", "Downloads")
    if not os.path.isdir(dl):
        return check("D0 downloads of this Plume stay in the test folder", False)
    first = set(t["id"] for t in cdpws.targets(CDP) if "plume.ui" in t["url"])
    p.js("send('private')")
    pv = wait_for(lambda: [t for t in cdpws.targets(CDP) if "plume.ui" in t["url"] and t["id"] not in first], 20)
    pui = cdpws.Session(pv[0]["webSocketDebuggerUrl"])
    wait_for(lambda: pui.eval("typeof send === 'function' && Array.isArray(S.tabs) && S.tabs.length > 0"), 20)
    p.go(url("/peeklink"), pui)
    s = cdpws.session(CDP, "/peeklink")
    click(s, "#a", 8)
    s.close()
    shown = wait_for(lambda: pui.eval("PEEK.url || ''"))
    p.go(url("/front"))  # the normal window becomes the current one
    s = cdpws.session(CDP, "/dlpage")
    click(s, "#d")
    s.close()
    names = "JSON.stringify(DLS.map(d=>d.name))"
    ok = wait_for(lambda: "guard-private" in pui.eval(names), 15)
    check("D1 honest: a peek of a private window downloads, listed there", shown and ok, pui.eval(names))
    check("D2 not in the normal window", "guard-private" not in p.js(names), p.js(names))
    pui.eval("send('quit')")
    pui.close()
    time.sleep(3)
    p.js("send('dl-list')")
    time.sleep(1)
    check("D3 nor once the private window is closed", "guard-private" not in p.js(names), p.js(names))
    p.quit()


for letter in PARTS:
    log("part", letter)
    try:
        {"W": part_w, "V": part_v, "E": part_e, "S": part_s, "D": part_d}[letter]()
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
