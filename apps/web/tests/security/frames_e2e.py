# -*- coding: utf-8 -*-
"""Plume Web: saved passwords in sign-in forms inside frames (night audit 2026-12-15, unit web-native, second pass).

page.js runs in every frame (wry adds its scripts to sub-frames on Windows), but a frame's messages only reach Plume if
Plume listens to that frame (WebView2: ICoreWebView2_4::FrameCreated, ICoreWebView2Frame2::WebMessageReceived; frames
inside frames: ICoreWebView2Frame7::FrameCreated). Before: nothing a frame sends reaches Plume, so neither filling nor
saving works in a sign-in form inside a frame.

A copy of the given plume.exe (WebView2Loader.dll next to it) runs on a throwaway LOCALAPPDATA and APPDATA (and
PLUME_SETUP_SANDBOX), its debug port on 127.0.0.1 only, every other host name resolving to nothing. Pages are served
here: the top page on 127.0.0.1:48211 (its own sign-in form), a frame of ANOTHER site, localhost:48212 (a sign-in
form), and inside that frame a nested frame, 127.0.0.2:48213 (a third site, so that DevTools shows it as its own
target; a sign-in form). The test vault holds test logins for each of the three (test values written here, never real ones). Every form reports what it holds to its
own server (that is how the test sees what was filled). No real click is needed: a field gets the focus by script,
and the person's choice is the bar's "fill" button (the same message the bar sends).

  F0  premise: page.js runs in the frame
  F1  a frame's sign-in form gets the bar, with that frame's own login only (not the top site's)
  F2  picking it fills the frame's form
  F3  the top site's password never reaches the frame, the frame's never reaches the top document
  F4  the same for a frame inside the frame (its own login, filled in it, nowhere else)
  F5  after the frame went to another site, picking the offered login fills nothing there
  F5b nor after it went to another page of its own site (only the document that asked is filled)
  F6  a login typed in the frame is offered for saving for the frame's site, and saved for it
  F7  a frame in a private tab: nothing offered, nothing to save (as for a private page)
  F8  nothing else a frame sends is obeyed (open a tab, peek, mouse gesture)
A frame's login is never filled without the person's pick in the bar: Plume cannot read, as it does for the page
itself, whether the person has just clicked in THAT frame.
  and the honest check: the top page still fills its own form.

    python frames_e2e.py <plume.exe> <label>      -> %TEMP%\\plume-night\\web-native-frames-<label>.txt
"""
import ctypes, http.server, json, os, shutil, subprocess, sys, threading, time
from ctypes import wintypes
import urllib.parse

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import cdpws  # noqa: E402

EXE = os.path.abspath(sys.argv[1])
LABEL = sys.argv[2] if len(sys.argv) > 2 else "run"
CDP, PT, PF, PN = 48210, 48211, 48212, 48213
GUARD = os.path.join(os.path.expanduser("~"), ".claude", "plume-notify", "fg.ps1")  # optional: stops the run while a game is in front
ROOT = os.path.join(os.environ["TEMP"], "plume-night", "web-native-frames", "%s-%d" % (LABEL, int(time.time())))
os.makedirs(os.path.dirname(ROOT), exist_ok=True)
OUT = open(os.path.join(os.environ["TEMP"], "plume-night", "web-native-frames-%s.txt" % LABEL), "w", encoding="utf-8")
user32 = ctypes.windll.user32
results = []

# test logins (invented values)
TOP = ("http://127.0.0.1:%d" % PT, "top-user", "PW-TOP-SITE")
FRM = ("http://localhost:%d" % PF, "frame-user", "PW-FRAME-SITE")
NST = ("http://127.0.0.2:%d" % PN, "nested-user", "PW-NESTED-SITE")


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
REPS = []  # (who, value) reported by the forms
LOCK = threading.Lock()

FORM = ("<form action='/sent' method=get id=f><input id=u name=u autocomplete=username><input id=p type=password name=p>"
        "<button id=go>Sign in</button></form>")
# each form reports to its own server what its two fields hold (on every change)
REPORT = ("const W=%s;const r=()=>fetch('/rep?w='+W+'&v='+encodeURIComponent(document.getElementById('u').value+'|'+document.getElementById('p').value));"
          "for(const i of ['u','p'])document.getElementById(i).addEventListener('input',r);")


def page(title, body, script=""):
    return ("<!doctype html><html><head><meta charset=utf-8><title>%s</title></head><body style='font:16px sans-serif'>%s"
            "<script>%s</script></body></html>" % (title, body, script)).encode()


def pages(port, path):
    if port == PT and path == "/top":
        return page("top", "<h1>top site</h1>" + FORM + "<iframe id=fr src='http://localhost:%d/flogin' style='width:600px;height:330px'></iframe>" % PF,
                    REPORT % "'top'")
    if port == PT and path == "/ptop":  # the same page, for the private tab
        return page("ptop", "<h1>top site</h1><iframe id=fr src='http://localhost:%d/plogin' style='width:600px;height:200px'></iframe>" % PF)
    if port == PF and path in ("/flogin", "/plogin"):
        nest = "<iframe id=nf src='http://127.0.0.2:%d/nlogin' style='width:560px;height:140px'></iframe>" % PN if path == "/flogin" else ""
        return page("frame", "<h2>frame site</h2>" + FORM + nest, REPORT % ("'frame'" if path == "/flogin" else "'pframe'"))
    if port == PN and path == "/nlogin":
        return page("nested", "<h3>nested site</h3>" + FORM, REPORT % "'nested'")
    if port == PN and path == "/moved":  # where the frame goes in F5 (another site than the login offered)
        return page("moved", "<h3>moved</h3>" + FORM, REPORT % "'moved'")
    if path == "/sent":
        return page("sent", "<p>signed in</p>")
    return None


class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_GET(self):
        u = urllib.parse.urlparse(self.path)
        port = self.server.server_address[1]
        if u.path == "/rep":
            q = urllib.parse.parse_qs(u.query)
            with LOCK:
                REPS.append((q.get("w", [""])[0], q.get("v", [""])[0]))
            body = b"ok"
        else:
            body = pages(port, u.path) or page("404", "nothing")
        self.send_response(200)
        self.send_header("Content-Type", "text/html" if u.path != "/rep" else "text/plain")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)


for ip, port in (("127.0.0.1", PT), ("127.0.0.1", PF), ("127.0.0.2", PN)):
    srv = http.server.ThreadingHTTPServer((ip, port), H)
    srv.daemon_threads = True
    threading.Thread(target=srv.serve_forever, daemon=True).start()


def reps(who):
    with LOCK:
        return [v for w, v in REPS if w == who]


def seen(secret):
    """Which forms ever held this password."""
    with LOCK:
        return sorted(set(w for w, v in REPS if secret in v))


# ---------------------------------------------------------------- sandbox
def stop_leftovers():
    ps = ("Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -like '*%s*' } | "
          "ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }") % ROOT.replace("'", "''")
    subprocess.run(["powershell", "-NoProfile", "-Command", ps], capture_output=True)


stop_leftovers()
shutil.rmtree(ROOT, ignore_errors=True)
app = os.path.join(ROOT, "app")
os.makedirs(app)
shutil.copy(EXE, os.path.join(app, "plume.exe"))
shutil.copy(os.environ.get("WV2_LOADER") or os.path.join(os.path.dirname(EXE), "WebView2Loader.dll"), app)
data = os.path.join(ROOT, "local", "Plume")
os.makedirs(data)
cfg = {"onboarded": True, "lang": "en", "theme": "dark", "defAsk": False, "restore": False, "mode": "full", "updAuto": False,
       "dlAsk": False, "hello": False, "hibp": False}
open(os.path.join(data, "plume.json"), "w", encoding="utf-8").write(json.dumps({"cfg": cfg}))
# uBlock Origin Lite (src/ubol.rs) counts as already decided here: otherwise any build would download it from GitHub
os.makedirs(os.path.join(data, "extensions"), exist_ok=True)
open(os.path.join(data, "extensions", "ubol.json"), "w", encoding="utf-8").write('{"done": true, "auto": false}')
rules = "MAP * ~NOTFOUND, EXCLUDE localhost, EXCLUDE 127.0.0.1, EXCLUDE 127.0.0.2"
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


def frame(part):
    """A DevTools session in the frame (or page) whose address contains `part`: the test's hands in that document."""
    return cdpws.session(CDP, part, wait=15)


def info(ui):
    r = ui.eval("JSON.stringify(S.info||null)")
    return json.loads(r) if isinstance(r, str) else None


def ask_in(sess):
    """The password field of that document gets the focus (what a click in it does): page.js asks Plume."""
    sess.eval("document.getElementById('u').value='';document.getElementById('p').value='';document.activeElement&&document.activeElement.blur();"
              "document.getElementById('p').focus()")


def vault_items(ui):
    ui.eval("if(!window.__pw){const o=window.P;window.P=(l)=>{window.__P=l;o&&o(l)};window.__pw=1};window.__P=null;send('vault-list')")
    r = wait_for(lambda: ui.eval("window.__P ? JSON.stringify(window.__P) : ''"), 8)
    return json.loads(r) if r else []


ui = None
try:
    time.sleep(16)  # debug-port freeze trap: no DevTools call before ~15 s
    ui = cdpws.session(CDP, "plume.ui")
    wait_for(lambda: ui.eval("typeof S === 'object' && typeof send === 'function'"), 20)
    log("ui state:", ui.eval("S.version"))

    # ---- test vault
    ui.eval("send('vault-create', {pw: 'plume-frames-test-master-1'})")
    wait_for(lambda: ui.eval("S.vault && S.vault.unlocked"), 10)
    for o, u, p in (TOP, FRM, NST):
        ui.eval("send('vault-add', {o: %s, u: %s, p: %s})" % (json.dumps(o), json.dumps(u), json.dumps(p)))
    time.sleep(1)
    log("vault:", ui.eval("JSON.stringify(S.vault)"))

    ui.eval("send('open', {u: %s})" % json.dumps("http://127.0.0.1:%d/top" % PT))
    wait_for(lambda: ui.eval("(S.tabs.find(t=>t.id===S.a)||{}).t") == "top", 20)
    fr = frame("localhost:%d/flogin" % PF)
    nf = frame("127.0.0.2:%d/nlogin" % PN)
    top = frame("127.0.0.1:%d/top" % PT)
    time.sleep(1)

    # F0 premise
    prem = fr.eval("typeof window.__plume") == "object"
    check("F0 premise: page.js runs in the frame", prem, "frame: __plume %s, chrome.webview %s" % (fr.eval("typeof window.__plume"), fr.eval("typeof (window.chrome&&chrome.webview)")))

    # F1 / F2 / F3 the frame's form
    ui.eval("send('info', {a: 'x'})")  # no bar left from before
    ask_in(fr)
    bar = wait_for(lambda: (lambda b: b if b and b.get("k") == "choose" else None)(info(ui)), 8)
    check("F1 a frame's sign-in form gets the bar with that frame's own login only",
          bool(bar) and bar.get("host") == "localhost:%d" % PF and bar.get("list") == [FRM[1]], "bar %s" % bar)
    if bar:
        ui.eval("send('info', {a: 'fill', i: 0})")
    got = wait_for(lambda: any(FRM[2] in v for v in reps("frame")), 8)
    check("F2 picking it fills the frame's form", bool(got) and reps("frame")[-1] == "%s|%s" % (FRM[1], FRM[2]), "frame form %s" % reps("frame")[-1:])

    # honest: the top page still fills its own form (and only it)
    ui.eval("send('info', {a: 'x'})")
    ask_in(top)
    tbar = wait_for(lambda: (lambda b: b if b and b.get("k") == "choose" else None)(info(ui)), 8)
    if tbar:
        ui.eval("send('info', {a: 'fill', i: 0})")
    tgot = wait_for(lambda: any(TOP[2] in v for v in reps("top")), 8)
    check("honest: the top page still fills its own form", bool(tgot) and bool(tbar) and tbar.get("list") == [TOP[1]], "bar %s, top form %s" % (tbar, reps("top")[-1:]))

    # F4 the nested frame
    ui.eval("send('info', {a: 'x'})")
    ask_in(nf)
    nbar = wait_for(lambda: (lambda b: b if b and b.get("k") == "choose" else None)(info(ui)), 8)
    if nbar:
        ui.eval("send('info', {a: 'fill', i: 0})")
    ngot = wait_for(lambda: any(NST[2] in v for v in reps("nested")), 8)
    check("F4 a frame inside the frame: its own login, filled in it", bool(ngot) and bool(nbar) and nbar.get("host") == "127.0.0.2:%d" % PN and nbar.get("list") == [NST[1]],
          "bar %s, nested form %s" % (nbar, reps("nested")[-1:]))
    time.sleep(1)
    check("F3 each password reached its own form only", seen(TOP[2]) in ([], ["top"]) and seen(FRM[2]) in ([], ["frame"]) and seen(NST[2]) in ([], ["nested"]),
          "top password seen by %s, frame's by %s, nested's by %s" % (seen(TOP[2]), seen(FRM[2]), seen(NST[2])))

    # F5 the frame asks (a new document: page.js asks once per document), then goes to another site before the person
    # picks: nothing filled there
    fr.close()
    top.eval("document.getElementById('fr').src = 'http://localhost:%d/flogin?f5=1'" % PF)
    fr = frame("localhost:%d/flogin?f5=1" % PF)
    wait_for(lambda: fr.eval("document.readyState") == "complete", 8)
    ui.eval("send('info', {a: 'x'})")
    ask_in(fr)
    bar5 = wait_for(lambda: (lambda b: b if b and b.get("k") == "choose" else None)(info(ui)), 8)
    fr.eval("location.href = 'http://127.0.0.2:%d/moved'" % PN)
    fr.close()
    mv = frame("127.0.0.2:%d/moved" % PN)
    wait_for(lambda: mv.eval("document.readyState") == "complete", 8)
    if bar5:
        ui.eval("send('info', {a: 'fill', i: 0})")
    time.sleep(2.5)
    check("F5 after the frame went to another site, the offered login fills nothing there", bool(bar5) and not any(FRM[2] in v for v in reps("moved")),
          "bar %s, moved form %s" % (bar5, reps("moved")[-1:] or "empty"))
    mv.close()

    # F5b the same, but the frame goes to another page of the SAME site: still not the document that asked, not filled
    top.eval("document.getElementById('fr').src = 'http://localhost:%d/flogin?f5b=1'" % PF)
    fr = frame("localhost:%d/flogin?f5b=1" % PF)
    wait_for(lambda: fr.eval("document.readyState") == "complete", 8)
    ui.eval("send('info', {a: 'x'})")
    ask_in(fr)
    bar5b = wait_for(lambda: (lambda b: b if b and b.get("k") == "choose" else None)(info(ui)), 8)
    n0 = len([v for v in reps("frame") if FRM[2] in v])
    fr.eval("location.href = 'http://localhost:%d/flogin?f5b=2'" % PF)
    fr.close()
    fr = frame("localhost:%d/flogin?f5b=2" % PF)
    wait_for(lambda: fr.eval("document.readyState") == "complete", 8)
    if bar5b:
        ui.eval("send('info', {a: 'fill', i: 0})")
    time.sleep(2.5)
    n1 = len([v for v in reps("frame") if FRM[2] in v])
    check("F5b after the frame went to another page of its own site, the login offered to the first page fills nothing", bool(bar5b) and n1 == n0,
          "bar %s, frame form fills before %d after %d, new page holds %r" % (bar5b, n0, n1, fr.eval("document.getElementById('u').value+'|'+document.getElementById('p').value")))

    # F8 nothing else a frame sends is obeyed (a page's other messages: open a tab, peek...)
    nt = ui.eval("S.tabs.length")
    for m in ({"c": "open-bg", "u": "http://127.0.0.1:%d/sent?bg=1" % PT}, {"c": "peek", "u": "http://127.0.0.1:%d/sent?pk=1" % PT}, {"c": "gesture", "g": "L"}):
        fr.eval("window.ipc.postMessage(%s)" % json.dumps(json.dumps(m)))
    time.sleep(2.5)
    check("F8 a frame's other messages (open a tab, peek, gesture) are ignored", ui.eval("S.tabs.length") == nt and not ui.eval("PEEK.url || ''")
          and (ui.eval("(S.tabs.find(t=>t.id===S.a)||{}).t") == "top"), "tabs %s -> %s, peek %r, active %r" % (nt, ui.eval("S.tabs.length"), ui.eval("PEEK.url || ''"), ui.eval("(S.tabs.find(t=>t.id===S.a)||{}).t")))
    fr.close()

    # F6 save from the frame (back to the sign-in page of the frame)
    top.eval("document.getElementById('fr').src = 'http://localhost:%d/flogin?again=1'" % PF)
    fr = frame("localhost:%d/flogin?again=1" % PF)
    wait_for(lambda: fr.eval("document.readyState") == "complete", 8)
    ui.eval("send('info', {a: 'x'})")
    fr.eval("document.getElementById('u').value='new-frame-user';document.getElementById('p').value='PW-NEW-FRAME';document.getElementById('f').requestSubmit()")
    sbar = wait_for(lambda: (lambda b: b if b and b.get("k") == "save" else None)(info(ui)), 8)
    if sbar:
        ui.eval("send('info', {a: 'save'})")
    time.sleep(1.5)
    items = vault_items(ui)
    saved = [x for x in items if x.get("u") == "new-frame-user"]
    check("F6 a login typed in the frame is offered and saved for the frame's site", bool(sbar) and sbar.get("host") == "localhost:%d" % PF and bool(saved)
          and all(x.get("o") == "localhost:%d" % PF for x in saved), "bar %s, saved %s" % (sbar, saved))
    fr.close()
    top.close()
    nf.close()

    # F7 a private tab: frames get nothing, and nothing is offered for saving
    first = set(t["id"] for t in cdpws.targets(CDP) if "plume.ui" in t["url"])
    ui.eval("send('private')")
    pv = wait_for(lambda: [t for t in cdpws.targets(CDP) if "plume.ui" in t["url"] and t["id"] not in first], 20)
    if pv:
        pui = cdpws.Session(pv[0]["webSocketDebuggerUrl"])
        wait_for(lambda: pui.eval("typeof S === 'object' && Array.isArray(S.tabs) && S.tabs.length > 0 && typeof send === 'function'"), 20)
        pui.eval("send('go', {u: %s})" % json.dumps("http://127.0.0.1:%d/ptop" % PT))
        pf = frame("localhost:%d/plogin" % PF)
        wait_for(lambda: pf.eval("document.readyState") == "complete", 8)
        ask_in(pf)
        time.sleep(2.5)
        b1 = info(pui)
        pf.eval("document.getElementById('u').value='priv-user';document.getElementById('p').value='PW-PRIVATE';document.getElementById('f').requestSubmit()")
        time.sleep(2.5)
        b2 = info(pui)
        check("F7 a frame in a private tab: nothing offered, nothing to save", not b1 and not b2 and not any(FRM[2] in v for v in reps("pframe")),
              "bar after focus %s, after submit %s, frame form %s" % (b1, b2, reps("pframe")[-1:]))
        pf.close()
        try:
            pui.eval("send('quit')", timeout=5)
        except Exception:
            pass
        pui.close()
    else:
        check("F7 a frame in a private tab: nothing offered, nothing to save", False, "no private window")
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
            proc.wait(30)
        except subprocess.TimeoutExpired:
            log("killing pid", proc.pid, "and its WebView2 processes")
            subprocess.run(["taskkill", "/PID", str(proc.pid), "/T", "/F"], capture_output=True)
    if ui:
        ui.close()

log("all reports:", REPS)
time.sleep(2)
stop_leftovers()
n_ok = sum(1 for r in results if r[1])
log("RESULT %d/%d passed" % (n_ok, len(results)))
OUT.close()
