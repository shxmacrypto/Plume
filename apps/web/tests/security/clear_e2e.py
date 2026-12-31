# -*- coding: utf-8 -*-
"""Plume Web: "clear on exit" clears every container, also one with no tab open when Plume closes.
Two runs of a copy of the given plume.exe (WebView2Loader.dll next to it) on the same throwaway LOCALAPPDATA and APPDATA
(and PLUME_SETUP_SANDBOX), debug port on 127.0.0.1 only, every host name except 127.0.0.1/localhost resolving to nothing.
Pages are served here. Windows open without activation; Plume is closed by its own "close window" message, then WM_CLOSE
to its own windows (by process id), killed by process id only if it hangs.
  Run 1: a tab in container 1 gets a cookie (c1=1), the tab is closed (no page of that container left), Plume closes.
  C1  run 2: a new tab in container 1 sends no c1 cookie (honest: in run 1 it did, before closing)
  C2  run 2: the normal profile's cookie (n=1) is cleared too
  C3, C4  run 2: "Clear browsing data" clears the normal profile and the container (cookies set again before)
    python clear_e2e.py <plume.exe> [label]      -> %TEMP%\\plume-clear-e2e\\<label>\\result.txt
"""
import ctypes, http.server, json, os, shutil, subprocess, sys, threading, time, urllib.parse
from ctypes import wintypes
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import cdpws  # noqa: E402

EXE = os.path.abspath(sys.argv[1])
LABEL = sys.argv[2] if len(sys.argv) > 2 else "run"
CDP, P1 = 48230, 48231
ROOT = os.path.join(os.environ["TEMP"], "plume-clear-e2e", "%s-%d" % (LABEL, int(time.time())))
os.makedirs(ROOT)
OUT = open(os.path.join(ROOT, "result.txt"), "w", encoding="utf-8")
user32 = ctypes.windll.user32
results = []


def log(*a):
    s = " ".join(str(x) for x in a)
    OUT.write(s + "\n")
    OUT.flush()
    print(s, flush=True)


def check(name, ok, detail=""):
    results.append((name, ok))
    log(("PASS" if ok else "FAIL"), name, "--", detail)


HITS = []  # (path, cookie header)
LOCK = threading.Lock()


class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_GET(self):
        u = urllib.parse.urlparse(self.path)
        with LOCK:
            HITS.append((u.path, self.headers.get("Cookie", "")))
        body = ("<!doctype html><title>%s</title><h1>%s</h1>" % (u.path[1:], u.path)).encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        if u.path == "/set-c1":
            self.send_header("Set-Cookie", "c1=1; Max-Age=86400; Path=/")
        if u.path == "/set-n":
            self.send_header("Set-Cookie", "n=1; Max-Age=86400; Path=/")
        self.end_headers()
        self.wfile.write(body)


srv = http.server.ThreadingHTTPServer(("127.0.0.1", P1), H)
srv.daemon_threads = True
threading.Thread(target=srv.serve_forever, daemon=True).start()


def cookies(path):
    with LOCK:
        return [c for p, c in HITS if p == path]


app = os.path.join(ROOT, "app")
os.makedirs(app)
shutil.copy(EXE, os.path.join(app, "plume.exe"))
shutil.copy(os.environ.get("WV2_LOADER") or os.path.join(os.path.dirname(EXE), "WebView2Loader.dll"), app)
data = os.path.join(ROOT, "local", "Plume")
os.makedirs(os.path.join(data, "extensions"))
cfg = {"onboarded": True, "lang": "en", "defAsk": False, "mode": "full", "updates": False, "restore": False,
       "containers": True, "contList": [{"id": 1, "name": "Work", "color": "blue"}],
       "clearExit": True, "clearWhen": "exit", "clrCookies": True, "clrStorage": True, "clearKeep": []}
open(os.path.join(data, "plume.json"), "w", encoding="utf-8").write(json.dumps({"cfg": cfg}))
open(os.path.join(data, "extensions", "ubol.json"), "w", encoding="utf-8").write('{"done": true, "auto": false}')
rules = "MAP * ~NOTFOUND, EXCLUDE localhost, EXCLUDE 127.0.0.1"
env = dict(os.environ, LOCALAPPDATA=os.path.join(ROOT, "local"), APPDATA=os.path.join(ROOT, "roaming"), PLUME_SETUP_SANDBOX="1",
           PLUME_SUITE_LANG="en", PLUME_UPDATE_FEED="http://127.0.0.1:%d/latest.json" % P1,
           WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=%d --remote-debugging-address=127.0.0.1 --disable-renderer-backgrounding --disable-backgrounding-occluded-windows "--host-resolver-rules=%s"' % (CDP, rules))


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


def wait_for(fn, secs=15.0):
    end = time.time() + secs
    while True:
        v = fn()
        if v or time.time() > end:
            return v
        time.sleep(0.5)


def url(p):
    return "http://127.0.0.1:%d%s" % (P1, p)


def run(steps):
    si = subprocess.STARTUPINFO()
    si.dwFlags |= subprocess.STARTF_USESHOWWINDOW
    si.wShowWindow = 4  # SW_SHOWNOACTIVATE
    proc = subprocess.Popen([os.path.join(app, "plume.exe")], env=env, startupinfo=si, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    log("plume pid", proc.pid)
    ui = None
    try:
        time.sleep(16)  # no DevTools call before ~15 s (debug-port trap)
        ui = cdpws.session(CDP, "plume.ui")
        wait_for(lambda: ui.eval("typeof send === 'function' && Array.isArray(S.tabs) && S.tabs.length > 0"), 20)
        steps(ui)
    finally:
        try:
            if ui:
                ui.eval("send('quit')", timeout=5)  # clear on exit runs here
        except Exception as e:
            log("quit:", e)
        try:
            proc.wait(20)
        except subprocess.TimeoutExpired:
            for h in windows_of(proc.pid):
                user32.PostMessageW(h, 0x0010, 0, 0)
            try:
                proc.wait(20)
            except subprocess.TimeoutExpired:
                subprocess.run(["taskkill", "/PID", str(proc.pid), "/T", "/F"], capture_output=True)
        if ui:
            ui.close()
    time.sleep(3)  # WebView2's own processes end after Plume


def cont_tab(ui, path):
    """Opens `path` in a new tab of container 1 and waits for the visit."""
    n0 = len(cookies(path))
    ui.eval("send('cont-new', {cn: 1})")
    time.sleep(1)
    ui.eval("send('go', {u: %s})" % json.dumps(url(path)))
    wait_for(lambda: len(cookies(path)) > n0)
    time.sleep(1)


def first_run(ui):
    ui.eval("send('go', {u: %s})" % json.dumps(url("/set-n")))
    wait_for(lambda: cookies("/set-n"))
    cont_tab(ui, "/set-c1")
    cont_tab(ui, "/check1")  # the cookie is there in run 1
    c = (ui.eval("(S.tabs.find(t=>t.id===S.a)||{}).c") or 0)
    check("honest: the tab is in container 1 and sends its cookie", c == 1 and any("c1=1" in x for x in cookies("/check1")), "container %s, cookies %s" % (c, cookies("/check1")))
    # every tab of container 1 closed: no page of that container is left when Plume closes
    ui.eval("S.tabs.filter(t=>t.c===1).forEach(t=>send('close',{id:t.id}))")
    time.sleep(2)
    left = ui.eval("S.tabs.filter(t=>t.c===1).length")
    check("honest: no tab of container 1 is open at exit", left == 0, "tabs left %s" % left)


def second_run(ui):
    cont_tab(ui, "/check2")
    ui.eval("send('new')")  # a normal tab
    time.sleep(1)
    ui.eval("send('go', {u: %s})" % json.dumps(url("/check3")))
    wait_for(lambda: cookies("/check3"))
    check("C1 the container's cookie is gone after clear on exit", bool(cookies("/check2")) and not any("c1=1" in x for x in cookies("/check2")), "cookies %s" % cookies("/check2"))
    check("C2 the normal profile's cookie is gone too", bool(cookies("/check3")) and not any("n=1" in x for x in cookies("/check3")), "cookies %s" % cookies("/check3"))

    # Settings > Privacy > Clear browsing data: the container too, with no tab of it open
    cont_tab(ui, "/set-c1")
    ui.eval("S.tabs.filter(t=>t.c===1).forEach(t=>send('close',{id:t.id}))")
    ui.eval("send('new')")
    time.sleep(1)
    ui.eval("send('go', {u: %s})" % json.dumps(url("/set-n")))
    time.sleep(3)
    ui.eval("send('go', {u: %s})" % json.dumps(url("/check4")))
    wait_for(lambda: cookies("/check4"))
    check("honest: the cookie is back before the button", any("n=1" in x for x in cookies("/check4")), "cookies %s" % cookies("/check4"))
    ui.eval("send('clear')")
    said = wait_for(lambda: ui.eval("$('toast').textContent"), 12)
    ui.eval("send('go', {u: %s})" % json.dumps(url("/check5")))
    wait_for(lambda: cookies("/check5"))
    check("C3 Clear browsing data: the normal profile", bool(cookies("/check5")) and not any("n=1" in x for x in cookies("/check5")), "%s, cookies %s" % (said, cookies("/check5")))
    cont_tab(ui, "/check6")
    check("C4 Clear browsing data: the container", bool(cookies("/check6")) and not any("c1=1" in x for x in cookies("/check6")), "cookies %s" % cookies("/check6"))


run(first_run)
run(second_run)
log("RESULT %d/%d passed" % (sum(1 for r in results if r[1]), len(results)))
OUT.close()
srv.shutdown()
