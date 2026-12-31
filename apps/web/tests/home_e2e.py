# -*- coding: utf-8 -*-
"""Plume Web: the new tab page, the star's bubble, messages over a page and "Try again" on a download, in the real window.
A copy of the given plume.exe (WebView2Loader.dll next to it) runs on a throwaway LOCALAPPDATA and APPDATA (and
PLUME_SETUP_SANDBOX: downloads land in the sandbox), its debug port on 127.0.0.1 only; every other host resolves to
nothing: nothing leaves the machine. Pages are served here. The window opens without activation.
Plume is closed by WM_CLOSE to its own windows (by process id), killed by process id only if it hangs.
  H1  a favorite added on the new tab page, renamed, moved, removed and put back with Undo; the file on disk follows
  H2  a frequent site hidden there stays hidden, and Undo shows it again
  H3  the star of a page opens its bubble: the page is a favorite with the name typed
  H4  a message is seen over a web page: the interface passes in front of it only at the message's place, then goes back
  H5  downloads whose connection drops: taken up again on the same line, or failed; "Try again" gets the file and leaves
      no empty tab
  H6  the DevTools stay in view while a menu is open
    python home_e2e.py <plume.exe> [label]      -> %TEMP%\\plume-home-e2e\\<label>\\result.txt and pictures of the window
"""
import ctypes, http.server, json, os, shutil, socket, subprocess, sys, threading, time, urllib.parse
from ctypes import wintypes
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "security"))
import cdpws  # noqa: E402

EXE = os.path.abspath(sys.argv[1])
LABEL = sys.argv[2] if len(sys.argv) > 2 else "run"
CDP, P1 = 48240, 48241
ROOT = os.path.join(os.environ["TEMP"], "plume-home-e2e", "%s-%d" % (LABEL, int(time.time())))
os.makedirs(ROOT)
OUT = open(os.path.join(ROOT, "result.txt"), "w", encoding="utf-8")
user32 = ctypes.windll.user32
user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))  # (else Windows gives the shapes of windows divided by the scale of the screen)
results = []
DL = "plume-home-%d.bin" % os.getpid()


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


PAGES = {"/story": page("Story", "<h1>A page</h1><p>Some text.</p><p><a id=dl href='/cut'>once</a> <a id=dl2 href='/bad'>bad</a> <a id=dl3 href='/lost' target=_blank>lost</a> <a id=dl4 href='/slow' target=_blank>slow</a>")}
HITS = []
REPAIRED = []
LOCK = threading.Lock()


class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_GET(self):
        u = urllib.parse.urlparse(self.path)
        with LOCK:
            HITS.append(u.path)
            # /cut: the connection drops half way, once; /bad: every time until REPAIRED; /lost: always
            cut = u.path == "/cut" and HITS.count("/cut") == 1 or u.path == "/bad" and not REPAIRED or u.path == "/lost"
        if u.path in ("/cut", "/bad", "/lost", "/slow"):
            body = b"plume " * 50000
            self.send_response(200)
            self.send_header("Content-Type", "application/octet-stream")
            self.send_header("Content-Disposition", 'attachment; filename="%s-%s"' % (u.path[1:], DL))
        else:
            body = PAGES.get(u.path) or page("404", "nothing")
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        if cut:
            self.wfile.write(body[:100000])
            self.wfile.flush()
            time.sleep(0.5)
            self.connection.shutdown(2)
            return
        if u.path == "/slow":
            for k in range(0, len(body), 60000):
                self.wfile.write(body[k:k + 60000])
                self.wfile.flush()
                time.sleep(0.8)
            return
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
cfg = {"onboarded": True, "lang": "en", "name": "Alex", "defAsk": False, "mode": "full", "dlAsk": False, "ab": True, "updates": False, "theme": "dark"}
now = int(time.time() * 1000)
FILE = os.path.join(data, "plume.json")
history = [{"u": "https://%s.example/" % n, "t": n.title(), "f": "", "n": now - i * 60000, "c": 9 - i} for i, n in enumerate(("orchid", "maple", "harbor"))]
open(FILE, "w", encoding="utf-8").write(json.dumps({"cfg": cfg, "bookmarks": [
    {"u": "https://atlas.example/", "t": "Atlas", "f": ""}, {"u": "https://birch.example/", "t": "Birch", "f": ""}], "history": history}))
open(os.path.join(data, "extensions", "ubol.json"), "w", encoding="utf-8").write('{"done": true, "auto": false}')
SANDBOX_DL = os.path.join(ROOT, "local", "Downloads")
rules = "MAP * ~NOTFOUND, EXCLUDE localhost, EXCLUDE 127.0.0.1"
env = dict(os.environ, LOCALAPPDATA=os.path.join(ROOT, "local"), APPDATA=os.path.join(ROOT, "roaming"), PLUME_SETUP_SANDBOX="1",
           PLUME_SUITE_LANG="en", PLUME_UPDATE_FEED="http://127.0.0.1:%d/latest.json" % P1,
           WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=%d --remote-debugging-address=127.0.0.1 --disable-renderer-backgrounding --disable-backgrounding-occluded-windows "--host-resolver-rules=%s"' % (CDP, rules))
for _ in range(60):  # the debug port of a run that has just ended: on a port still taken the engine listens elsewhere
    with socket.socket() as probe:
        if probe.connect_ex(("127.0.0.1", CDP)):
            try:
                probe2 = socket.create_server(("127.0.0.1", CDP), reuse_port=False)
                probe2.close()
                break
            except OSError:
                pass
    time.sleep(1)
si = subprocess.STARTUPINFO()
si.dwFlags |= subprocess.STARTF_USESHOWWINDOW
si.wShowWindow = 4  # SW_SHOWNOACTIVATE
proc = subprocess.Popen([os.path.join(app, "plume.exe")], env=env, startupinfo=si, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
log("plume pid", proc.pid)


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


def click(sess, sel):
    r = sess.eval("(()=>{const e=document.querySelector(%s);const b=e.getBoundingClientRect();return [b.left+b.width/2,b.top+b.height/2]})()" % json.dumps(sel))
    sess.call("Input.dispatchMouseEvent", {"type": "mouseMoved", "x": r[0], "y": r[1]})
    for ty in ("mousePressed", "mouseReleased"):
        sess.call("Input.dispatchMouseEvent", {"type": ty, "x": r[0], "y": r[1], "button": "left", "clickCount": 1})
    time.sleep(0.4)


def saved():
    time.sleep(0.4)  # (reading the file at the very moment Plume replaces it would make that replacement fail)
    try:
        return json.load(open(FILE, encoding="utf-8"))
    except (OSError, ValueError):
        return {}


def marks():
    return [(b["t"], b["u"]) for b in saved().get("bookmarks", [])]


def photo(name):
    """The whole window, pages included, even behind other windows."""
    try:
        from PIL import Image
    except ImportError:
        return
    gdi, h = ctypes.windll.gdi32, max(windows_of(proc.pid), key=lambda w: size(w)[0] * size(w)[1])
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


def size(h):
    r = wintypes.RECT()
    user32.GetWindowRect(h, ctypes.byref(r))
    return r.right - r.left, r.bottom - r.top


def cut_out(x, y):
    """Is the point (interface px) in the shape of a child window that was given one? None: no child has a shape."""
    gdi, found = ctypes.windll.gdi32, []
    k = float(ui.eval("devicePixelRatio"))

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def each(c, _):
        rgn = gdi.CreateRectRgn(0, 0, 0, 0)
        if user32.GetWindowRgn(c, rgn) > 1:
            found.append(bool(gdi.PtInRegion(rgn, int(x * k), int(y * k))))
        gdi.DeleteObject(rgn)
        return True

    for top in windows_of(proc.pid):
        user32.EnumChildWindows(top, each, 0)
    return any(found) if found else None


def url(p):
    return "http://127.0.0.1:%d%s" % (P1, p)


ui = None
try:
    time.sleep(16)  # no DevTools call before ~15 s (debug-port trap)
    for left in range(20, -1, -1):  # a busy PC: the window may take longer
        try:
            ui = cdpws.session(CDP, "plume.ui")
            break
        except Exception:
            if not left:
                raise
            time.sleep(3)
    wait_for(lambda: ui.eval("typeof send === 'function' && Array.isArray(S.tabs) && S.tabs.length > 0"), 20)
    ui.eval("document.querySelector('.tile') || 0")
    check("honest: the profile is shown", ui.eval("S.bm.length") == 2 and ui.eval("document.querySelectorAll('.tile[data-fq]').length") == 3)
    photo("1-new-tab")
    # H1
    click(ui, "[data-f=tl-add]")
    wait_for(lambda: ui.eval("document.activeElement.id") == "tlu", 10)
    ui.call("Input.insertText", {"text": "cinder.example/maps"})
    ui.eval("$('tln').focus()")
    ui.call("Input.insertText", {"text": "Cinder"})
    ui.eval("$('tlf').requestSubmit()")
    ok = wait_for(lambda: marks()[-1:] == [("Cinder", "https://cinder.example/maps")], 6)
    check("H1 added at the end, with https, and saved", ok, str(marks()))
    ui.eval("tileMove(2, -1)")
    check("H1 moved", wait_for(lambda: [m[0] for m in marks()] == ["Atlas", "Cinder", "Birch"], 6), str(marks()))
    ui.eval("tileEdit(1)")
    time.sleep(0.4)
    ui.eval("$('tln').value = 'Maps'; $('tlf').requestSubmit()")
    check("H1 renamed", wait_for(lambda: marks()[1] == ("Maps", "https://cinder.example/maps"), 6), str(marks()))
    ui.eval("tileDel(0)")
    gone = wait_for(lambda: len(marks()) == 2, 6)
    click(ui, "#toast .mini")
    check("H1 removed, then back at its place with Undo", gone and wait_for(lambda: [m[0] for m in marks()] == ["Atlas", "Maps", "Birch"], 6), str(marks()))
    # H2
    ui.eval("freqHide(0)")
    hid = wait_for(lambda: saved().get("cfg", {}).get("freqHide") == ["orchid.example"], 6)
    left = ui.eval("[...document.querySelectorAll('.tile[data-fq]')].map(x => x.dataset.u)")
    click(ui, "#toast .mini")
    check("H2 hidden and saved, shown again with Undo", hid and left == ["https://maple.example/", "https://harbor.example/"]
          and wait_for(lambda: saved().get("cfg", {}).get("freqHide") == [], 6), str(left))
    # H3
    ui.eval("send('go', {u: %s})" % json.dumps(url("/story")))
    wait_for(lambda: ui.eval("(S.tabs.find(t=>t.id===S.a)||{}).t") == "Story", 20)
    time.sleep(1)
    click(ui, "#star")
    time.sleep(0.6)
    photo("2-star")
    wait_for(lambda: ui.eval("document.activeElement.id") == "fvn", 10)
    ui.eval("$('fvn').select()")
    ui.call("Input.insertText", {"text": "My story"})
    ui.eval("$('fvf').requestSubmit()")
    check("H3 the star's bubble: a favorite with the name typed", wait_for(lambda: ("My story", url("/story")) in marks(), 6), str(marks()))
    time.sleep(0.5)
    # H4
    check("honest: no shape while nothing is over the page", cut_out(5, 5) is None)
    ui.eval("send('star')")  # as Ctrl+D: removed, with a message
    shown = wait_for(lambda: ui.eval("$('toast').classList.contains('on')"), 5)
    time.sleep(0.6)
    r = ui.eval("(()=>{const r=$('toast').getBoundingClientRect();return [r.left,r.top,r.width,r.height,innerWidth,innerHeight]})()")
    photo("3-message-over-page")
    inside, page_mid = cut_out(r[0] + r[2] / 2, r[1] + r[3] / 2), cut_out(r[4] / 2, r[5] / 2)
    check("H4 the message is in front of the page, at its place only", shown and inside is True and page_mid is False, "%s inside=%s middle=%s" % (r, inside, page_mid))
    click(ui, "#toast .mini")
    check("H4 Undo from there", wait_for(lambda: ("My story", url("/story")) in marks(), 6), str(marks()))
    check("H4 then the interface goes back behind the page", wait_for(lambda: cut_out(5, 5) is None, 6))
    # H5
    pg = cdpws.session(CDP, "/story")
    lines = "JSON.stringify(DLS.map(d => [d.name, d.state]))"
    whole = lambda d: os.path.getsize(d) == 300000 and os.path.normcase(os.path.dirname(d)) == os.path.normcase(SANDBOX_DL)
    done = lambda: json.loads(ui.eval("JSON.stringify(DLS.filter(d=>d.state==='done').map(d=>d.path))") or "[]")
    click(pg, "#dl")
    d = wait_for(done, 25)
    check("H5 a connection cut once: the engine asks again, one line in the list, the whole file", bool(d) and whole(d[0]) and hits("/cut") == 2 and ui.eval("DLS.length") == 1,
          "%s requests %d" % (ui.eval(lines), hits("/cut")))
    ui.eval("send('dl-rm', {id: DLS[0].id})")
    check("H5 its line is removed, the file stays", wait_for(lambda: ui.eval("DLS.length") == 0, 5) and os.path.isfile(d[0]))
    tabs = ui.eval("S.tabs.length")
    click(pg, "#dl2")
    bad = wait_for(lambda: ui.eval("DLS.length === 1 && DLS[0].state === 'fail'"), 40)
    check("H5 cut every time: one line, that says it failed", bad, "%s requests %d" % (ui.eval(lines), hits("/bad")))
    ui.eval("setMode('dl')")
    time.sleep(0.6)
    photo("4-failed")
    REPAIRED.append(1)
    click(ui, "[data-dl=retry]")
    d = wait_for(done, 25)
    time.sleep(1)
    check("H5 tried again: the whole file, one line, no tab left", bool(d) and whole(d[0]) and ui.eval("DLS.length") == 1 and ui.eval("S.tabs.length") == tabs,
          "%s tabs %s -> %s" % (ui.eval(lines), tabs, ui.eval("S.tabs.length")))
    ui.eval("setMode(null); send('dl-rm', {id: DLS[0].id})")
    # H6
    ui.eval("send('dev')")
    ok = wait_for(lambda: ui.eval("$('dt').classList.contains('on')"), 5)
    ui.eval("setMode('menu')")
    time.sleep(0.8)
    r = ui.eval("(()=>{const r=$('dt').getBoundingClientRect();return [r.left+200,r.top+r.height/2,innerWidth/2,(r.top+$('hdr').offsetHeight)/2]})()")
    photo("5-menu-and-devtools")
    check("H6 the DevTools stay in view behind an open menu", ok and cut_out(r[0], r[1]) is True and cut_out(r[2], r[3]) is False, str(r))
    ui.eval("setMode(null); send('dev')")
    # a link that opens a new tab: the engine says nothing about its download, its file does
    click(pg, "#dl4")
    d = wait_for(done, 25)
    check("H5 a slow file from a link that opens a new tab is seen to the end", bool(d) and whole(d[0]) and ui.eval("S.tabs.length") == tabs, ui.eval(lines))
    ui.eval("send('dl-rm', {id: DLS[0].id})")
    click(pg, "#dl3")
    check("H5 the same, cut for good: it ends as failed", wait_for(lambda: ui.eval("DLS.length === 1 && DLS[0].state === 'fail'"), 40), ui.eval(lines))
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
