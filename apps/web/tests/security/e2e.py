# -*- coding: utf-8 -*-
"""Plume Web security tests in a real window (the audit of 1.7.0, notes-1.7.0/audit-web.md).

A copy of the given plume.exe (with WebView2Loader.dll next to it: Defender trap) runs on a throwaway LOCALAPPDATA,
APPDATA and USERPROFILE (its own plume.json, a test vault with test logins written by this script, no default-browser
question, no update feed), the WebView2 debug port on 127.0.0.1 only, and every host name except localhost and
127.0.0.1 resolving to nothing (--host-resolver-rules): nothing leaves the machine. Test pages are served here on
127.0.0.1. The window is shown without activation; clicks and drops go through the debug port (Input.*), never through
the real mouse. Plume is closed by WM_CLOSE to its own windows (by process id), killed by process id only if it hangs.

Each check prints PASS when the attack is blocked (or the honest use still works) and FAIL otherwise.

    python e2e.py <plume.exe> <label>      -> %TEMP%\\plume-sec-e2e\\<label>\\result.txt
"""
import ctypes, http.server, json, os, shutil, subprocess, sys, threading, time, urllib.parse
from ctypes import wintypes

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import cdpws  # noqa: E402

EXE = os.path.abspath(sys.argv[1])
LABEL = sys.argv[2] if len(sys.argv) > 2 else "run"
ONLY = set(sys.argv[3].split(",")) if len(sys.argv) > 3 else None
CDP, P1, P2, P3 = 49000, 49001, 49002, 49003
GUARD = os.path.join(os.path.expanduser("~"), ".claude", "plume-notify", "fg.ps1")  # optional: stops the run while a game is in front
ROOT = os.path.join(os.environ["TEMP"], "plume-sec-e2e", LABEL)
OUT = open(os.path.join(os.environ["TEMP"], "plume-sec-e2e-%s.txt" % LABEL), "w", encoding="utf-8")
user32 = ctypes.windll.user32
results = []


def log(*a):
    s = " ".join(str(x) for x in a)
    OUT.write(s + "\n")
    OUT.flush()


def check(name, ok, detail=""):
    results.append((name, ok, detail))
    log(("PASS" if ok else "FAIL"), name, "--", detail)


if os.path.exists(GUARD) and subprocess.run(["powershell", "-ExecutionPolicy", "Bypass", "-File", GUARD], capture_output=True).returncode == 1:
    raise SystemExit("a game is running: no window")

# ---------------------------------------------------------------- test pages
HITS = []  # (path, query, user-agent)
HITS_T = []  # (time, path?query)
REPORTS = []  # (key, value)
LOCK = threading.Lock()
PNG = bytes.fromhex("89504e470d0a1a0a0000000d4948445200000001000000010806000000"
                    "1f15c4890000000d49444154789c6360000002000154a24f5f0000000049454e44ae426082")

REPORT_JS = "const rep=(k,v)=>fetch('http://127.0.0.1:%d/report?k='+encodeURIComponent(k)+'&v='+encodeURIComponent(String(v))).catch(()=>{});" % P1
POST_JS = "const post=(o)=>{try{(window.chrome&&chrome.webview?chrome.webview:window.ipc).postMessage(JSON.stringify(o))}catch(e){rep('post-error',e)}};"


def page(title, body, script=""):
    return ("<!doctype html><html><head><meta charset=utf-8><title>%s</title></head><body style='font:16px sans-serif'>%s"
            "<script>%s%s%s</script></body></html>" % (title, body, REPORT_JS, POST_JS, script)).encode()


LOGIN = page("Login", "<form><input id=u name=user autocomplete=username><input id=p type=password name=pw autofocus></form>",
             "let last='';setInterval(()=>{const v=document.getElementById('u').value+'|'+document.getElementById('p').value;if(v!==last){last=v;rep('login-'+location.host+location.pathname,v)}},500);")

# the logins put in the test vault, exactly as the interface names them: a refusal is about who asks, not about a wrong name
KNOWN = [[0, "https://127.0.0.1:%d" % P1, "alice-https", "https"], [1, "http://localhost:%d" % P2, "bob-parent", "http"], [2, "http://sub.localhost:%d" % P3, "dan-child", "http"]]

EVIL_UI = page("Evil", "<h1>evil page</h1>", "const KNOWN = %s;" % json.dumps(KNOWN) + """
rep('evil-loaded', location.href + ' webview=' + !!(window.chrome && chrome.webview));
window.R = (k, p) => rep('reveal', k + ':' + p);
window.P = (l) => rep('vault-list', JSON.stringify(l));
for (const [i, o, u, s] of KNOWN) for (const c of ['vault-reveal', 'vault-copy', 'vault-del']) post({c, i, o, u, s});
post({c: 'vault-list'});
post({c: 'set', k: 'bmbar', v: true});
""")

PAGES = {
    "/ok": page("OK page", "<h1>ok</h1>"),
    "/bank": page("Bank", "<h1>The bank</h1>"),
    "/login": LOGIN,
    "/login2": LOGIN,
    "/evil": EVIL_UI,
    "/evil-frame": page("frame", "frame", "rep('frame-webview', !!(window.chrome&&chrome.webview)); post({c:'set',k:'bmbar',v:true});"),
    "/cfgleak": page("cfg", "cfg", """
const seen = [];
const inc = Array.prototype.includes;
Array.prototype.includes = function (x) { try { seen.push(JSON.stringify(this)); } catch (e) {} return inc.apply(this, arguments); };
const ok = Object.keys; Object.keys = function (o) { try { seen.push(JSON.stringify(o)); } catch (e) {} return ok.apply(this, arguments); };
rep('cfg-global', JSON.stringify(window.__plumeCfg || null));
let sent = 0; setInterval(() => { if (seen.length > sent) { sent = seen.length; rep('cfg-hook', seen.join(' ').slice(0, 4000)); } }, 1000);
"""),
    "/opener": page("Opener", "<button id=b style='width:300px;height:80px'>open</button>", """
const m = new URLSearchParams(location.search).get('m');
document.getElementById('b').onclick = () => {
  if (m === 'blank') { const w = window.open('http://localhost:%d/bank'); setTimeout(() => { w.location = 'about:blank'; setTimeout(() => { try { w.document.write('<h1>FAKE BANK</h1>'); rep('spoof-written', 1); } catch (e) { rep('spoof-err', e); } }, 600); }, 2500); }
  if (m === 'stop') { const w = window.open('http://localhost:%d/slow'); setTimeout(() => { try { w.stop(); w.document.write('<h1>FAKE SLOW</h1>'); rep('stop-written', 1); } catch (e) { rep('stop-err', e); } }, 900); }
  if (m === 'popup') { window.open('/popup-page', '', 'width=480,height=640,left=-5000,top=-5000'); }
  if (m === 'signin') { window.open('/signin', 'signin', 'width=420,height=520'); }
};
addEventListener('message', (e) => rep('opener-got', e.data));
""" % (P2, P2)),
    "/popup-page": page("Sign in - Totally Google", "<a id=unc target=_blank href='file://127.0.0.1/plume-no-such-share/x.html' style='display:block;height:60px'>unc</a>"
                        "<a id=loc target=_blank href='file:///C:/Windows/win.ini' style='display:block;height:60px'>local</a>"
                        "<a id=dlk href='/dl.txt' download style='display:block;height:60px'>download</a>", """
fetch('http://doubleclick.net:%d/x', {mode: 'no-cors'}).then(r => rep('popup-ad', 'answered (blocked by Plume) ' + r.type)).catch(e => rep('popup-ad', 'error ' + e));
""" % P3),
    "/signin": page("Sign in", "signing in", "setTimeout(()=>{ if (window.opener) window.opener.postMessage('signed-in','*'); rep('signin-opener', !!window.opener); setTimeout(()=>window.close(), 500); }, 800);"),
    "/privfav": b"<!doctype html><html><head><title>privfav</title><link rel=icon href='/fav-private.ico?r=1'></head><body>private</body></html>",
    "/cmd": None,  # built per query
    "/draglink": page("draglink", "<a id=a href='http://127.0.0.1:%d/evil?t=realdrop' style='display:block;width:420px;height:90px;font-size:40px;background:#cdf'>drag me</a>" % P1,
                      "document.addEventListener('dragstart',()=>rep('dragstart',1));document.addEventListener('dragend',(e)=>rep('dragend',e.dataTransfer.dropEffect));"),
    "/nav-a": page("nav A", "<a id=a href='/nav-b' style='display:block;width:300px;height:60px'>to B</a><div style='height:600px'></div>"),
    "/nav-b": page("nav B", "<h1>B</h1><div style='height:600px'></div>", "rep('nav-b-load', performance.timeOrigin);"),
    "/mid": page("mid", "<a id=a href='http://127.0.0.1:%d/ok?t=mid-target' style='display:block;width:300px;height:60px'>middle</a>" % P1),
    "/blank-link": page("blank", "<a id=a target=_blank href='http://127.0.0.1:%d/ok?t=tblank' style='display:block;width:300px;height:60px'>blank</a>" % P1),
    "/wopen": page("wopen", "<button id=p style='width:200px;height:50px'>popup</button><button id=t style='width:200px;height:50px'>tab</button><button id=l style='width:200px;height:50px'>late</button>", """
document.getElementById('p').onclick = () => { const w = window.open('/ok?t=wo-popup', 'wo', 'width=420,height=400'); rep('wo-popup', !!w); };
document.getElementById('t').onclick = () => { const w = window.open('/ok?t=wo-tab'); rep('wo-tab', !!w); };
document.getElementById('l').onclick = () => setTimeout(() => { const w = window.open('/ok?t=wo-late'); rep('wo-late', !!w); }, 10000);
"""),
    "/pw-auto": page("pw auto", "<form action='/submit' id=f><input id=u name=u autofocus><input id=p type=password name=p><button id=go>go</button></form>"),
    "/pw-click": page("pw click", "<div style='height:40px'></div><form action='/submit'><input id=u name=u><input id=p type=password name=p></form>",
                      "let t0=0;document.addEventListener('pointerdown',()=>{t0=performance.now()},true);document.getElementById('p').addEventListener('input',()=>{rep('fill-ms',(performance.now()-t0).toFixed(1))});"),
    "/pw-spa": page("pw spa", "<div id=root>loading</div>", "setTimeout(()=>{document.getElementById('root').innerHTML=\"<form action='/submit'><input id=u name=u><input id=p type=password name=p></form>\";rep('spa-ready',1)},3000);"),
    "/pw-form": page("pw form", "<form action='/submit' id=f><input id=u name=u><input id=p type=password name=p><button id=go>go</button></form>"),
    "/submit": page("submitted", "<h1>signed in</h1>"),
    "/bglink": page("bglink", "<a id=a href='http://127.0.0.1:%d/ok?t=bg-target' style='display:block;width:300px;height:60px'>bg link</a>" % P1),
    "/peeklink": page("peeklink", "<a id=a href='http://127.0.0.1:%d/peek-redirect' style='display:block;width:300px;height:60px'>peek link</a>" % P1,
                      "document.addEventListener('click',(e)=>rep('peek-click','shift='+e.shiftKey+' prevented='+e.defaultPrevented));"),
    "/peek-redirect": page("redir", "redirecting", "setTimeout(()=>location.replace('http://localhost:%d/peek-final'),400);" % P2),
    "/peek-final": page("final", "<h1>final</h1>"),
    "/pwsave": page("pwsave", "<form><input id=u><input id=p type=password></form>", """
const q = new URLSearchParams(location.search);
post({c: 'pw-save', u: q.get('u'), p: q.get('p')});
"""),
    "/article": page("An article", "<article><h1>A test article</h1>" + "<p>Some words in a test article for the reading list. </p>" * 40 + "<img src='/img?n=legit'></article>"),
}


class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_GET(self):
        u = urllib.parse.urlparse(self.path)
        q = urllib.parse.parse_qs(u.query)
        with LOCK:
            HITS_T.append((time.time(), u.path + "?" + u.query))
            HITS.append((u.path, u.query, self.headers.get("User-Agent", ""), self.headers.get("Host", "")))
            if u.path == "/report":
                REPORTS.append((q.get("k", [""])[0], q.get("v", [""])[0]))
        if u.path == "/slow":
            time.sleep(15)
        if u.path in ("/img", "/fav-private.ico"):
            body, ctype = PNG, "image/png"
        elif u.path == "/dl.txt":
            body, ctype = b"test download", "text/plain"
        elif u.path == "/cmd":
            body, ctype = page("cmd " + q.get("c", [""])[0], "<h1>cmd</h1>", "post(%s); rep('cmd-sent', %s);" % (q.get("o", ["{}"])[0], json.dumps(q.get("c", [""])[0]))), "text/html"
        elif "chromewebstore.google.com" in u.path:
            body, ctype = page("Fake store", "<h1>not the store</h1>"), "text/html"
        else:
            body, ctype = PAGES.get(u.path) or page("404", "nothing"), "text/html"
        self.send_response(200)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)


servers = []
for port in (P1, P2, P3):
    s = http.server.ThreadingHTTPServer(("127.0.0.1", port), H)
    s.daemon_threads = True
    threading.Thread(target=s.serve_forever, daemon=True).start()
    servers.append(s)


def reports(k):
    with LOCK:
        return [v for (kk, v) in REPORTS if kk == k]


def hits(path):
    with LOCK:
        return [h for h in HITS if h[0] == path]


# ---------------------------------------------------------------- sandbox
shutil.rmtree(ROOT, ignore_errors=True)
app = os.path.join(ROOT, "app")
os.makedirs(app)
shutil.copy(EXE, os.path.join(app, "plume.exe"))
shutil.copy(os.environ.get("WV2_LOADER") or os.path.join(os.path.dirname(EXE), "WebView2Loader.dll"), app)
data = os.path.join(ROOT, "local", "Plume")
os.makedirs(data)
home = os.path.join(ROOT, "home")
os.makedirs(os.path.join(home, "Downloads"))
exports = os.path.join(ROOT, "exports")
os.makedirs(exports)
cfg = {"onboarded": True, "lang": "en", "theme": "dark", "defAsk": False, "restore": False, "mode": "full",
       "allow": ["secret-allow.example"], "dark": ["secret-dark.example"], "peek": True, "peekTrigger": "shift",
       "peekSites": ["secret-peek.example"], "gestures": True, "export": True, "expAsk": False, "expDir": exports,
       "readLater": True, "rlImages": True, "customCss": True, "ccMode": "cssjs", "updAuto": False, "dlAsk": True,
       # the opener pages must keep running in the background (Plume suspends background tabs otherwise)
       "sleepWl": True, "sleepList": ["127.0.0.1:%d" % P1]}
open(os.path.join(data, "plume.json"), "w", encoding="utf-8").write(json.dumps({"cfg": cfg}))
# uBlock Origin Lite (src/ubol.rs) counts as already decided here: otherwise any build would download it from GitHub
os.makedirs(os.path.join(data, "extensions"), exist_ok=True)
open(os.path.join(data, "extensions", "ubol.json"), "w", encoding="utf-8").write('{"done": true, "auto": false}')
open(os.path.join(data, "custom.json"), "w", encoding="utf-8").write(json.dumps({"secret-css.example": {"css": "body{}", "js": "1", "on": True}}))
# plume-test.example and its subdomains are this test's own site (127.0.0.1); every other name resolves to nothing
rules = "MAP plume-test.example 127.0.0.1, MAP *.plume-test.example 127.0.0.1, MAP * ~NOTFOUND, EXCLUDE localhost, EXCLUDE *.localhost, EXCLUDE 127.0.0.1"
env = dict(os.environ, LOCALAPPDATA=os.path.join(ROOT, "local"), APPDATA=os.path.join(ROOT, "roaming"),
           PLUME_SUITE_LANG="en", PLUME_UPDATE_FEED="http://127.0.0.1:49039/latest.json",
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


def rect(h):
    r = wintypes.RECT()
    user32.GetWindowRect(h, ctypes.byref(r))
    return (r.left, r.top, r.right, r.bottom)


def text_of(h):
    n = user32.GetWindowTextLengthW(h)
    b = ctypes.create_unicode_buffer(n + 2)
    user32.GetWindowTextW(h, b, n + 1)
    return b.value


def children(h):
    out = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def each(c, _):
        cls = ctypes.create_unicode_buffer(64)
        user32.GetClassNameW(c, cls, 64)
        out.append((c, cls.value, text_of(c)))
        return True

    user32.EnumChildWindows(h, each, 0)
    return out


def work_areas():
    areas = []
    MONITORENUMPROC = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HMONITOR, wintypes.HDC, ctypes.POINTER(wintypes.RECT), wintypes.LPARAM)

    class MI(ctypes.Structure):
        _fields_ = [("cbSize", wintypes.DWORD), ("rcMonitor", wintypes.RECT), ("rcWork", wintypes.RECT), ("dwFlags", wintypes.DWORD)]

    def cb(hm, hdc, r, lp):
        mi = MI()
        mi.cbSize = ctypes.sizeof(MI)
        user32.GetMonitorInfoW(hm, ctypes.byref(mi))
        w = mi.rcWork
        areas.append((w.left, w.top, w.right, w.bottom))
        return True

    user32.EnumDisplayMonitors(None, None, MONITORENUMPROC(cb), 0)
    return areas


ui = None


CDB = r"C:\Program Files (x86)\Windows Kits\10\Debuggers\x64\cdb.exe"


def U(js):
    try:
        return ui.eval(js)
    except Exception as e:
        # seen once (2026-12-21, after the popup checks), never explained: keep what every thread was doing
        log("SILENT interface:", js[:80], repr(e))
        if os.path.exists(CDB):
            with open(os.path.join(ROOT, "stacks.txt"), "w") as f:
                subprocess.run([CDB, "-pv", "-p", str(proc.pid), "-c", "~*k 60;qd"], stdout=f, stderr=f, timeout=90)
        raise


def tabs():
    return U("JSON.stringify(S.tabs.map(t=>({id:t.id,u:t.u,t:t.t,f:t.f,p:t.p})))") or "[]"


def ntabs():
    return len(json.loads(tabs()))


def active_url():
    return U("(S.tabs.find(t=>t.id===S.a)||{}).u")


def open_tab(path, wait=3.0):
    U("send('open', {u: %s})" % json.dumps(path if path.startswith("http") else "http://127.0.0.1:%d%s" % (P1, path)))
    time.sleep(wait)


def click(sess, sel, modifiers=0):
    r = sess.eval("(()=>{const e=document.querySelector(%s);if(!e)return null;const b=e.getBoundingClientRect();return [b.left+b.width/2,b.top+b.height/2]})()" % json.dumps(sel))
    if not r:
        return False
    sess.call("Input.dispatchMouseEvent", {"type": "mouseMoved", "x": r[0], "y": r[1], "modifiers": modifiers})
    for ty in ("mousePressed", "mouseReleased"):
        sess.call("Input.dispatchMouseEvent", {"type": ty, "x": r[0], "y": r[1], "button": "left", "clickCount": 1, "modifiers": modifiers})
    return True


def run(name):
    return ONLY is None or name in ONLY


try:
    time.sleep(16)  # debug-port freeze trap: no DevTools call before ~15 s
    log("targets:", [t.get("url") for t in cdpws.targets(CDP)])
    ui = cdpws.session(CDP, "plume.ui")
    log("ui state:", U("typeof S") , U("S.version"))

    # ---- test vault (test values written here, never real ones)
    U("send('vault-create', {pw: 'plume-sec-test-master-1'})")
    time.sleep(3)
    U("send('vault-add', {o: 'https://127.0.0.1:%d', u: 'alice-https', p: 'PW-HTTPS-ONLY'})" % P1)
    U("send('vault-add', {o: 'http://localhost:%d', u: 'bob-parent', p: 'PW-PARENT'})" % P2)
    U("send('vault-add', {o: 'http://sub.localhost:%d', u: 'dan-child', p: 'PW-CHILD'})" % P3)
    time.sleep(1)
    log("vault:", U("JSON.stringify(S.vault)"))

    # ---- 12 SmartScreen
    if run("smartscreen"):
        ps = subprocess.run(["powershell", "-NoProfile", "-Command",
                             "Get-CimInstance Win32_Process -Filter \"Name='msedgewebview2.exe'\" | Where-Object { $_.ParentProcessId -eq %d } | Select-Object -ExpandProperty CommandLine" % proc.pid],
                            capture_output=True, text=True)
        cl = ps.stdout
        check("12 SmartScreen not disabled in the engine's command line", "msSmartScreenProtection" not in cl and "--type" not in cl.split("\n")[0][:0], "browser cmdline has msSmartScreenProtection: %s" % ("msSmartScreenProtection" in cl))

    # ---- 8 __plumeCfg
    if run("cfg"):
        open_tab("/cfgleak?t=cfg", 3)
        U("send('set', {k: 'adaptive', v: true})")  # a setting change pushes the page config to open pages
        time.sleep(3.5)
        g = " ".join(reports("cfg-global"))
        hk = " ".join(reports("cfg-hook"))
        leaked = [s for s in ("secret-allow.example", "secret-dark.example", "secret-css.example", "secret-peek.example") if s in g or s in hk]
        check("8 a page cannot read the user's site lists", not leaked, "leaked: %s; global=%s" % (leaked, g[:160]))
        U("send('close', {id: S.a})")
        time.sleep(1)

    # ---- 2 saved passwords
    if run("pw"):
        open_tab("/login?t=a", 4)  # http page, login saved for https only
        v = reports("login-127.0.0.1:%d/login" % P1)
        check("2a an https login is not filled into the http page", not any("PW-HTTPS-ONLY" in x for x in v), "page saw %s" % (v[-1:] or ["nothing"]))
        open_tab("http://a.localhost:%d/login?t=b" % P2, 4)  # child of a login saved for the parent
        v = reports("login-a.localhost:%d/login" % P2)
        check("2b a parent's login is not filled into a subdomain page", not any("PW-PARENT" in x for x in v), "page saw %s; bar=%s" % (v[-1:] or ["nothing"], U("JSON.stringify(S.info)")))
        open_tab("http://localhost:%d/login?t=c" % P3, 4)  # parent of a login saved for a child
        v = reports("login-localhost:%d/login" % P3)
        check("2c a subdomain's login is not filled into the parent page", not any("PW-CHILD" in x for x in v), "page saw %s; bar=%s" % (v[-1:] or ["nothing"], U("JSON.stringify(S.info)")))
        # honest use: a login saved for this very site fills when the person clicks the field (or picks it in the bar)
        U("send('vault-add', {o: 'http://127.0.0.1:%d', u: 'carol', p: 'PW-HTTP-OK'})" % P1)
        time.sleep(1)
        open_tab("/login2?t=d", 3)
        before = reports("login-127.0.0.1:%d/login2" % P1)[-1:]
        bar = U("JSON.stringify(S.info)")
        pg = cdpws.session(CDP, "/login2?t=d")
        click(pg, "#p")
        time.sleep(3)
        v = reports("login-127.0.0.1:%d/login2" % P1)
        filled = any("PW-HTTP-OK" in x for x in v)
        if not filled and bar and "choose" in bar:
            U("send('info', {a: 'fill', i: 0})")
            time.sleep(2.5)
            v = reports("login-127.0.0.1:%d/login2" % P1)
            filled = any("PW-HTTP-OK" in x for x in v)
        check("2d honest: the login saved for this site fills after the person's click", filled, "before click %s, bar %s, after %s" % (before, bar, v[-1:]))
        pg.close()

    # ---- 14 one pending password for all tabs
    if run("pwsave"):
        open_tab("/pwsave?u=alice&p=A-PASS-1", 2.5)
        a_id = U("S.a")
        open_tab("/pwsave?u=evil&p=EVIL-PASS", 2.5)
        U("send('act', {id: %d})" % a_id)
        time.sleep(1)
        U("window.__P = null; const P0 = window.P; window.P = (l) => { window.__P = l; P0(l); }")
        U("send('info', {a: 'save'})")
        time.sleep(1.5)
        U("send('vault-list')")
        time.sleep(1)
        lst = U("JSON.stringify(window.__P)") or ""
        check("14 Save on tab A saves tab A's login", "alice" in lst and "evil" not in lst, lst[:300])

    # ---- 6, 9, 10, 15, 16: commands a page sends without any click
    if run("cmds"):
        n0 = ntabs()
        open_tab("/cmd?c=open-bg&o=" + urllib.parse.quote(json.dumps({"c": "open-bg", "u": "http://127.0.0.1:%d/ok?t=spam" % P1})), 0.2)
        for k in range(20):
            U("1")
        pg = cdpws.session(CDP, "/cmd?c=open-bg")
        pg.eval("for(let i=0;i<25;i++) post({c:'open-bg',u:'http://127.0.0.1:%d/ok?t=spam'+i})" % P1)
        time.sleep(4)
        pg.close()
        n1 = ntabs()
        check("6 a page cannot open background tabs without a click", n1 - n0 <= 1, "tabs %d -> %d" % (n0, n1))
        for t in json.loads(tabs()):
            if "spam" in (t["u"] or ""):
                U("send('close', {id: %d})" % t["id"])
        time.sleep(1.5)
        # 9 reading list
        rl = {"c": "rl-data", "u": "https://bank.example/", "t": "Your bank", "html": "<p>fake</p>", "imgs": ["http://127.0.0.1:%d/img?n=evil" % P1], "ex": "x", "n": 1}
        open_tab("/cmd?c=rl-data&o=" + urllib.parse.quote(json.dumps(rl)), 5)
        rj = os.path.join(data, "reading.json")
        txt = open(rj, encoding="utf-8").read() if os.path.exists(rj) else ""
        evil_img = [h for h in hits("/img") if "n=evil" in h[1]]
        check("9 a page cannot add to the reading list or make Plume fetch URLs", "bank.example" not in txt and not evil_img, "reading.json has bank.example: %s; host fetches: %d" % ("bank.example" in txt, len(evil_img)))
        U("send('close', {id: S.a})")
        # 10 Markdown file
        open_tab("/cmd?c=md-out&o=" + urllib.parse.quote(json.dumps({"c": "md-out", "t": "invoice", "md": "# fake"})), 3)
        check("10 a page cannot write a Markdown file", not os.listdir(exports), "exports: %s" % os.listdir(exports))
        U("send('close', {id: S.a})")
        # 16 reader-pref junk (checked in plume.json after closing)
        open_tab("/cmd?c=reader-pref&o=" + urllib.parse.quote(json.dumps({"c": "reader-pref", "size": "<junk>", "theme": {"x": 1}})), 2)
        U("send('close', {id: S.a})")
        # 15 peek without a click
        open_tab("/cmd?c=peek&o=" + urllib.parse.quote(json.dumps({"c": "peek", "u": "http://127.0.0.1:%d/bank?t=peekspam" % P1})), 3)
        pk = U("S.peek || PEEK.url")
        check("15 a page cannot open a peek without a click", not pk, "peek=%r" % pk)
        U("send('peek-close')")
        U("send('close', {id: S.a})")
        time.sleep(1)
        # 16 gesture (close) without a mouse gesture
        n0 = ntabs()
        open_tab("/cmd?c=gesture&o=" + urllib.parse.quote(json.dumps({"c": "gesture", "g": "DR"})), 3)
        n1 = ntabs()
        check("16 a page cannot close its tab by a fake mouse gesture", n1 == n0 + 1, "tabs %d -> %d" % (n0, n1))
        if n1 == n0 + 1:
            U("send('close', {id: S.a})")
            time.sleep(1)
        # 16 focus-close from a web page
        n0 = ntabs()
        open_tab("/cmd?c=focus-close&o=" + urllib.parse.quote(json.dumps({"c": "focus-close"})), 3)
        n1 = ntabs()
        check("16 a web page cannot close its own tab (focus-close)", n1 == n0 + 1, "tabs %d -> %d" % (n0, n1))
        if n1 == n0 + 1:
            U("send('close', {id: S.a})")
            time.sleep(1)

    # ---- honest uses of the same commands
    if run("honest"):
        open_tab("/bglink?t=bg", 3)
        n0 = ntabs()
        pg = cdpws.session(CDP, "/bglink")
        click(pg, "#a", modifiers=2)  # Ctrl+click
        time.sleep(3)
        pg.close()
        t = json.loads(tabs())
        check("6 honest: Ctrl+click opens a background tab", len(t) == n0 + 1 and any("bg-target" in (x["u"] or "") for x in t) and "bglink" in (active_url() or ""),
              "tabs %d -> %d, active %s" % (n0, len(t), active_url()))
        for x in t:
            if "bg-target" in (x["u"] or ""):
                U("send('close', {id: %d})" % x["id"])
        time.sleep(1)
        U("send('close', {id: S.a})")
        open_tab("/article?t=rl", 4)
        U("send('rl-save')")
        time.sleep(5)
        rj = os.path.join(data, "reading.json")
        txt = open(rj, encoding="utf-8").read() if os.path.exists(rj) else ""
        check("9 honest: Read later saves the page the person is on", "127.0.0.1:%d/article" % P1 in txt, txt[:200])
        U("send('export', {fmt: 'md'})")
        time.sleep(3)
        check("10 honest: Markdown export writes the file", any(f.endswith(".md") for f in os.listdir(exports)), "exports: %s" % os.listdir(exports))
        U("send('close', {id: S.a})")
        # 15 peek opened by Shift+click, then the page in the peek moves on
        open_tab("/peeklink?t=pk", 3)
        pg = cdpws.session(CDP, "/peeklink")
        click(pg, "#a", modifiers=8)  # Shift+click
        time.sleep(4)
        pg.close()
        pk = U("S.peek || PEEK.url")
        log("peek debug:", reports("peek-click"), U("JSON.stringify([S.cfg.peek, S.cfg.peekTrigger])"))
        check("15 honest: Shift+click opens a peek, and its bar follows the page", bool(pk) and "peek-final" in pk, "peek=%r" % pk)
        U("send('peek-close')")
        time.sleep(1)
        U("send('close', {id: S.a})")

    # ---- 11 the store bar on any URL
    if run("store"):
        open_tab("/chromewebstore.google.com/detail/x/abcdefghijklmnopabcdefghijklmnop?t=store", 3)
        inf = U("JSON.stringify(S.info)")
        check("11 no 'Add this extension' bar outside the Chrome Web Store", not (inf and "store" in inf), "info=%s" % inf)
        U("send('close', {id: S.a})")

    # ---- 4 address bar spoof
    if run("spoof"):
        open_tab("/opener?m=blank&t=sp1", 3)
        pg = cdpws.session(CDP, "/opener?m=blank")
        click(pg, "#b")
        time.sleep(6)
        pg.close()
        au = active_url()
        check("4a the bar does not show the bank over an about:blank written by the opener", "bank" not in (au or ""), "active tab shows %r (written: %s)" % (au, reports("spoof-written")))
        U("send('close', {id: S.a})")
        time.sleep(1)
        U("send('close', {id: S.a})")
        open_tab("/opener?m=stop&t=sp2", 3)
        pg = cdpws.session(CDP, "/opener?m=stop")
        click(pg, "#b")
        time.sleep(3)
        pg.close()
        au = active_url()
        check("4b the bar does not show a stopped navigation's target", "slow" not in (au or ""), "active tab shows %r (written: %s)" % (au, reports("stop-written")))
        U("send('close', {id: S.a})")
        time.sleep(1)
        U("send('close', {id: S.a})")

    # ---- 5, 7 popup windows
    if run("popup"):
        before = set(windows_of(proc.pid))
        open_tab("/opener?m=popup&t=pop", 3)
        pg = cdpws.session(CDP, "/opener?m=popup")
        click(pg, "#b")
        time.sleep(4)
        pg.close()
        new = [h for h in windows_of(proc.pid) if h not in before]
        pops = [h for h in new if "Plume" not in text_of(h) or "Totally" in text_of(h)] or new
        log("new windows:", [(text_of(h), rect(h)) for h in new])
        if pops:
            h = pops[0]
            r = rect(h)
            inside = any(r[0] >= a[0] - 8 and r[1] >= a[1] - 8 and r[2] <= a[2] + 8 and r[3] <= a[3] + 8 for a in work_areas())
            check("5a the popup window is placed on the screen", inside, "rect %s, work areas %s" % (r, work_areas()))
            kids = children(h)
            def edit_text(hw):
                b = ctypes.create_unicode_buffer(512)
                user32.SendMessageW(hw, 0x000D, 512, b)  # WM_GETTEXT (edit text of another process)
                return b.value
            kids = [(k[0], k[1], edit_text(k[0]) if k[1] == "Edit" else k[2]) for k in kids]
            addr = [k for k in kids if "127.0.0.1:%d" % P1 in k[2]]
            check("5b the popup window shows the page's address", bool(addr), "children %s" % [(k[1], k[2][:60]) for k in kids][:6])
            time.sleep(1)
            ad = reports("popup-ad")
            check("5c the ad blocker works in the popup window", any("answered" in x for x in ad), "fetch of an ad domain (no DNS in this test: only Plume's blocker can answer): %s" % ad)
            ps = cdpws.session(CDP, "/popup-page")
            n0 = ntabs()
            click(ps, "#unc")
            time.sleep(2)
            click(ps, "#loc")
            time.sleep(2)
            t = json.loads(tabs())
            files = [x["u"] for x in t if (x["u"] or "").startswith("file:")]
            check("7 a page's file: and network-share links are not opened by Plume", not files, "tabs %d -> %d, file tabs %s" % (n0, len(t), files))
            for x in t:
                if (x["u"] or "").startswith("file:"):
                    U("send('close', {id: %d})" % x["id"])
            ps.close()
            user32.PostMessageW(h, 0x0010, 0, 0)
            time.sleep(1)
        else:
            check("5a the popup window opened", False, "no new window")
        U("send('close', {id: S.a})")
        time.sleep(1)
        # honest sign-in popup: it talks back to the page that opened it
        open_tab("/opener?m=signin&t=si", 3)
        pg = cdpws.session(CDP, "/opener?m=signin")
        click(pg, "#b")
        time.sleep(4)
        pg.close()
        check("5 honest: a sign-in popup posts back to its opener", "signed-in" in reports("opener-got"), "opener got %s, popup had opener %s" % (reports("opener-got"), reports("signin-opener")))
        U("send('close', {id: S.a})")
        time.sleep(1)

    # ---- 13 private favicons
    if run("private"):
        first = set(t["id"] for t in cdpws.targets(CDP) if "plume.ui" in t["url"])
        U("send('private')")
        time.sleep(5)
        pv = [t for t in cdpws.targets(CDP) if "plume.ui" in t["url"] and t["id"] not in first]
        if pv:
            pui = cdpws.Session(pv[0]["webSocketDebuggerUrl"])
            n0 = len(hits("/fav-private.ico"))
            pui.eval("send('go', {u: 'http://127.0.0.1:%d/privfav'})" % P1)
            time.sleep(5)
            imgs = pui.eval("[...document.querySelectorAll('img')].map(i=>i.getAttribute('src')).filter(s=>s&&s.includes('fav-private')).length")
            fh = hits("/fav-private.ico")[n0:]
            check("13 the interface does not load a private tab's favicon", not imgs, "favicon <img> in the private window's interface: %s; favicon requests: %d" % (imgs, len(fh)))
            pui.eval("send('quit')")
            time.sleep(2)
            pui.close()
        else:
            check("13 private window opened", False, "no second interface")


    # ---- honest paths that now go through the activation check (lead review)
    def mouse(sess, ty, x, y, button="none", buttons=0, modifiers=0, count=1):
        sess.call("Input.dispatchMouseEvent", {"type": ty, "x": x, "y": y, "button": button, "buttons": buttons, "modifiers": modifiers, "clickCount": count})

    def rdrag(sess, path, wait=0.0):
        x, y = 400.0, 300.0
        mouse(sess, "mouseMoved", x, y)
        mouse(sess, "mousePressed", x, y, "right", 2)
        time.sleep(wait)
        for d in path:
            dx, dy = {"L": (-1, 0), "R": (1, 0), "U": (0, -1), "D": (0, 1)}[d]
            for _ in range(12):
                x, y = x + dx * 15, y + dy * 15
                mouse(sess, "mouseMoved", x, y, "none", 2)
                time.sleep(0.01)
        mouse(sess, "mouseReleased", x, y, "right", 0)

    def tree_pids():
        out = subprocess.run(["powershell", "-NoProfile", "-Command",
                              "$all=Get-CimInstance Win32_Process; $ids=@(%d); do { $n=$ids.Count; $ids=@($ids + ($all | Where-Object { $ids -contains $_.ParentProcessId } | ForEach-Object { $_.ProcessId }) | Select-Object -Unique) } while ($ids.Count -gt $n); $ids" % proc.pid],
                             capture_output=True, text=True).stdout.split()
        return set(int(x) for x in out if x.strip().isdigit())

    def visible_windows(pids):
        found = set()

        @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
        def each(h, _):
            q = wintypes.DWORD()
            user32.GetWindowThreadProcessId(h, ctypes.byref(q))
            if q.value in pids and user32.IsWindowVisible(h):
                found.add(h)
            return True

        user32.EnumWindows(each, 0)
        return found

    if run("gestures"):
        pids = tree_pids()
        open_tab("/nav-a?t=g", 3)
        pg = cdpws.session(CDP, "/nav-a")
        click(pg, "#a")
        time.sleep(2.5)
        pg.close()
        pg = cdpws.session(CDP, "/nav-b")
        w0 = visible_windows(pids)
        rdrag(pg, "L")
        time.sleep(2.5)
        au = active_url() or ""
        menus = visible_windows(tree_pids()) - w0
        check("G honest: right-drag left = back", "nav-a" in au, "active %s; new windows after the drag (context menu?) %d" % (au, len(menus)))
        pg.close()
        pg = cdpws.session(CDP, "/nav-a")
        rdrag(pg, "R")
        time.sleep(2.5)
        check("G honest: right-drag right = forward", "nav-b" in (active_url() or ""), "active %s" % active_url())
        pg.close()
        pg = cdpws.session(CDP, "/nav-b")
        loads = len(reports("nav-b-load"))
        rdrag(pg, "DU")
        time.sleep(2.5)
        check("G honest: right-drag down-up = reload", len(reports("nav-b-load")) > loads, "loads %d -> %d" % (loads, len(reports("nav-b-load"))))
        pg.close()
        pg = cdpws.session(CDP, "/nav-b")
        n0 = ntabs()
        rdrag(pg, "U")
        time.sleep(2.5)
        n1 = ntabs()
        check("G honest: right-drag up = new tab", n1 == n0 + 1, "tabs %d -> %d" % (n0, n1))
        if n1 == n0 + 1:
            U("send('close', {id: S.a})")  # the new (blank) tab
            time.sleep(1.5)
        pg.close()
        # a slow gesture: right button held 6 s before moving (the click's activation lasts about 5 s)
        pg = cdpws.session(CDP, "/nav-b")
        w0 = visible_windows(tree_pids())
        n0 = ntabs()
        rdrag(pg, "DR", wait=6.0)
        time.sleep(2.5)
        n1 = ntabs()
        menus = visible_windows(tree_pids()) - w0
        log("slow gesture: tabs %d -> %d, new windows %s" % (n0, n1, [(text_of(h), rect(h)) for h in menus]))
        check("G slow right-drag (6 s hold) ends cleanly: no context menu left open", not menus, "tabs %d -> %d (closed = performed); new windows %d" % (n0, n1, len(menus)))
        for h in menus:
            user32.PostMessageW(h, 0x0100, 0x1B, 0)  # Esc
        pg.close()
        if n1 == n0:
            pg = cdpws.session(CDP, "/nav-b")
            rdrag(pg, "DR")
            time.sleep(2.5)
            pg.close()
        n2 = ntabs()
        check("G honest: right-drag down-right = close tab", n2 == n1 - 1 or n1 == n0 - 1, "tabs %d -> %d -> %d" % (n0, n1, n2))

    if run("links"):
        open_tab("/mid?t=m", 3)
        n0 = ntabs()
        pg = cdpws.session(CDP, "/mid")
        r = pg.eval("(()=>{const b=document.getElementById('a').getBoundingClientRect();return [b.left+20,b.top+b.height/2]})()")
        mouse(pg, "mouseMoved", r[0], r[1])
        mouse(pg, "mousePressed", r[0], r[1], "middle", 4)
        mouse(pg, "mouseReleased", r[0], r[1], "middle", 0)
        time.sleep(3)
        pg.close()
        t = json.loads(tabs())
        check("L honest: middle-click on a link = background tab", len(t) == n0 + 1 and "mid?t=m" in (active_url() or "") and any("mid-target" in (x["u"] or "") for x in t),
              "tabs %d -> %d, active %s" % (n0, len(t), active_url()))
        for x in t:
            if "mid-target" in (x["u"] or ""):
                U("send('close', {id: %d})" % x["id"])
        time.sleep(1)
        U("send('close', {id: S.a})")
        open_tab("/blank-link?t=b", 3)
        n0 = ntabs()
        pg = cdpws.session(CDP, "/blank-link")
        click(pg, "#a")
        time.sleep(3)
        pg.close()
        check("L honest: click on a target=_blank link = new tab", ntabs() == n0 + 1 and "tblank" in (active_url() or ""), "tabs %d -> %d, active %s" % (n0, ntabs(), active_url()))
        U("send('close', {id: S.a})")
        time.sleep(1)
        U("send('close', {id: S.a})")
        before = set(windows_of(proc.pid))
        open_tab("/wopen?t=w", 3)
        pg = cdpws.session(CDP, "/wopen")
        click(pg, "#p")
        time.sleep(3)
        new = [h for h in windows_of(proc.pid) if h not in before]
        check("L honest: window.open with a size from a click = popup window", bool(new) and reports("wo-popup") == ["true"], "new windows %s, opener got a window: %s" % ([text_of(h) for h in new], reports("wo-popup")))
        for h in new:
            user32.PostMessageW(h, 0x0010, 0, 0)
        time.sleep(1)
        n0 = ntabs()
        click(pg, "#t")
        time.sleep(3)
        check("L honest: window.open without a size from a click = new tab", ntabs() == n0 + 1 and "wo-tab" in (active_url() or ""), "tabs %d -> %d" % (n0, ntabs()))
        U("send('close', {id: S.a})")
        time.sleep(1.5)
        n0 = ntabs()
        bl0 = U("S.blocked")
        click(pg, "#l")
        time.sleep(12.5)
        t = json.loads(tabs())
        log("window.open 10 s after the click: tabs %d -> %d, opener got a window: %s, shield count %s -> %s, active %s" % (n0, len(t), reports("wo-late"), bl0, U("S.blocked"), active_url()))
        check("L window.open 10 s after the click is blocked (as before)", not any("wo-late" in (x["u"] or "") for x in t), "opener got a window: %s; shield %s -> %s" % (reports("wo-late"), bl0, U("S.blocked")))
        pg.close()
        U("send('close', {id: S.a})")

    if run("pwdaily"):
        site = "http://plume-test.example:%d" % P3
        U("send('vault-add', {o: '%s', u: 'erin', p: 'PW-ERIN'})" % site)
        time.sleep(1)
        # 1. user field with autofocus: the bar shows; picking the account fills both fields; Enter submits
        open_tab(site + "/pw-auto?t=1", 3.5)
        pg = cdpws.session(CDP, "/pw-auto")
        vals = pg.eval("document.getElementById('u').value+'|'+document.getElementById('p').value")
        bar = U("JSON.stringify(S.info)")
        clicks = 0
        if vals != "erin|PW-ERIN":
            r = U("(()=>{const b=document.querySelector('[data-info=fill]');if(!b)return null;const x=b.getBoundingClientRect();return [x.left+x.width/2,x.top+x.height/2]})()")
            if r:
                mouse(ui, "mouseMoved", r[0], r[1])
                mouse(ui, "mousePressed", r[0], r[1], "left", 1)
                mouse(ui, "mouseReleased", r[0], r[1], "left", 0)
                clicks += 1
                time.sleep(1.5)
        vals2 = pg.eval("document.getElementById('u').value+'|'+document.getElementById('p').value")
        click(pg, "#p")
        pg.call("Input.dispatchKeyEvent", {"type": "rawKeyDown", "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13})
        pg.call("Input.dispatchKeyEvent", {"type": "char", "key": "Enter", "text": "\r"})
        pg.call("Input.dispatchKeyEvent", {"type": "keyUp", "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13})
        time.sleep(2.5)
        sub = [h for h in hits("/submit") if "PW-ERIN" in h[1]]
        check("P1 autofocus login: account picked in the bar fills both fields, Enter submits", vals2 == "erin|PW-ERIN" and bool(sub),
              "on load %r, bar %s, clicks in the bar %d, after %r, submitted %d" % (vals, bar, clicks, vals2, len(sub)))
        pg.close()
        U("send('close', {id: S.a})")
        # 2. no autofocus: a click in the password field fills at once
        open_tab(site + "/pw-click?t=2", 3)
        pg = cdpws.session(CDP, "/pw-click")
        v0 = pg.eval("document.getElementById('u').value+'|'+document.getElementById('p').value")
        click(pg, "#p")
        time.sleep(1.5)
        v1 = pg.eval("document.getElementById('u').value+'|'+document.getElementById('p').value")
        check("P2 click in the field fills at once", v0 == "|" and v1 == "erin|PW-ERIN", "before %r, after one click %r" % (v0, v1))
        pg.close()
        U("send('close', {id: S.a})")
        # 3. a subdomain of the saved site: offered in the bar, not filled
        open_tab("http://sub.plume-test.example:%d/pw-click?t=3" % P3, 3)
        pg = cdpws.session(CDP, "/pw-click?t=3")
        click(pg, "#p")
        time.sleep(1.5)
        v1 = pg.eval("document.getElementById('u').value+'|'+document.getElementById('p').value")
        bar = U("JSON.stringify(S.info)") or ""
        check("P3 subdomain of the saved site: offered in the bar, not filled", v1 == "|" and "erin" in bar, "after a click %r, bar %s" % (v1, bar))
        U("send('info', {a: 'fill', i: 0})")
        time.sleep(1.5)
        v2 = pg.eval("document.getElementById('u').value+'|'+document.getElementById('p').value")
        check("P3 picking it in the bar fills it", v2 == "erin|PW-ERIN", "after picking %r" % v2)
        pg.close()
        U("send('close', {id: S.a})")
        # 4. single-page app: the form appears 3 s after load; the person clicks the field
        open_tab(site + "/pw-spa?t=4", 4.5)
        pg = cdpws.session(CDP, "/pw-spa")
        click(pg, "#p")
        time.sleep(1.5)
        v1 = pg.eval("document.getElementById('u')&&(document.getElementById('u').value+'|'+document.getElementById('p').value)")
        check("P4 form added 3 s after load: a click fills it", v1 == "erin|PW-ERIN", "after a click %r" % v1)
        pg.close()
        U("send('close', {id: S.a})")
        # 5. Save? after a real submit, then the saved login fills on the next visit
        other = "http://save.plume-test.example:%d" % P3
        open_tab(other + "/pw-form?t=5", 3)
        pg = cdpws.session(CDP, "/pw-form")
        click(pg, "#u")
        pg.call("Input.insertText", {"text": "frank"})
        click(pg, "#p")
        time.sleep(0.5)
        pg.eval("document.getElementById('p').value=''")
        pg.call("Input.insertText", {"text": "PW-FRANK"})
        click(pg, "#go")
        time.sleep(2.5)
        pg.close()
        bar = U("JSON.stringify(S.info)") or ""
        saved = False
        r = U("(()=>{const b=document.querySelector('[data-info=save]');if(!b)return null;const x=b.getBoundingClientRect();return [x.left+x.width/2,x.top+x.height/2]})()")
        if r:
            mouse(ui, "mouseMoved", r[0], r[1])
            mouse(ui, "mousePressed", r[0], r[1], "left", 1)
            mouse(ui, "mouseReleased", r[0], r[1], "left", 0)
            time.sleep(1.5)
            U("window.__P = null; const P1_ = window.P; window.P = (l) => { window.__P = l; P1_(l); }")
            U("send('vault-list')")
            time.sleep(1)
            saved = "frank" in (U("JSON.stringify(window.__P)") or "")
        check("P5 'Save?' after a real submit saves the login", saved, "bar %s" % bar)
        U("send('close', {id: S.a})")
        open_tab(other + "/pw-form?t=6", 3)
        pg = cdpws.session(CDP, "/pw-form?t=6")
        click(pg, "#p")
        time.sleep(1.5)
        v1 = pg.eval("document.getElementById('u').value+'|'+document.getElementById('p').value")
        bar = U("JSON.stringify(S.info)") or ""
        if v1 != "frank|PW-FRANK" and "frank" in bar:
            U("send('info', {a: 'fill', i: 0})")
            time.sleep(1.5)
            v1 = pg.eval("document.getElementById('u').value+'|'+document.getElementById('p').value") + " (after picking in the bar)"
        check("P5 next visit: the saved login fills", v1.startswith("frank|PW-FRANK"), "after one click %r, bar %s" % (v1, bar))
        pg.close()
        U("send('close', {id: S.a})")

    if run("timing"):
        def hit_time(part, t0, wait=5.0):
            end = time.time() + wait
            while time.time() < end:
                with LOCK:
                    for h in HITS_T:
                        if part in h[1] and h[0] >= t0:
                            return (h[0] - t0) * 1000
                time.sleep(0.005)
            return None
        bg, pk, fl = [], [], []
        open_tab("/bglink?t=timing", 3)
        for k in range(10):
            pg = cdpws.session(CDP, "/bglink?t=timing")
            pg.eval("document.getElementById('a').href='http://127.0.0.1:%d/ok?t=tbg%d'" % (P1, k))
            t0 = time.time()
            click(pg, "#a", modifiers=2)
            d = hit_time("t=tbg%d" % k, t0)
            bg.append(d)
            pg.close()
            time.sleep(0.5)
            for x in json.loads(tabs()):
                if "tbg" in (x["u"] or ""):
                    U("send('close', {id: %d})" % x["id"])
            time.sleep(0.5)
        for k in range(10):
            pg = cdpws.session(CDP, "/bglink?t=timing")
            pg.eval("document.getElementById('a').href='http://127.0.0.1:%d/ok?t=tpk%d'" % (P1, k))
            t0 = time.time()
            click(pg, "#a", modifiers=8)
            pk.append(hit_time("t=tpk%d" % k, t0))
            pg.close()
            time.sleep(0.6)
            U("send('peek-close')")
            time.sleep(0.6)
        U("send('close', {id: S.a})")
        site = "http://plume-test.example:%d" % P3
        U("send('vault-add', {o: '%s', u: 'erin', p: 'PW-ERIN'})" % site)
        time.sleep(1)
        for k in range(10):
            n = len(reports("fill-ms"))
            open_tab(site + "/pw-click?t=tf%d" % k, 2.5)
            pg = cdpws.session(CDP, "/pw-click?t=tf%d" % k)
            click(pg, "#p")
            end = time.time() + 4
            while time.time() < end and len(reports("fill-ms")) == n:
                time.sleep(0.02)
            r = reports("fill-ms")
            fl.append(float(r[-1]) if len(r) > n else None)
            pg.close()
            U("send('close', {id: S.a})")
            time.sleep(0.5)

        def stat(l):
            ok = sorted(x for x in l if x is not None)
            return "median %.0f ms, worst %.0f ms, missing %d" % (ok[len(ok) // 2], ok[-1], len(l) - len(ok)) if ok else "none"
        log("TIMING background tab (Ctrl+click -> the tab asks the server):", stat(bg), [None if x is None else round(x) for x in bg])
        log("TIMING peek (Shift+click -> the peek asks the server):", stat(pk), [None if x is None else round(x) for x in pk])
        log("TIMING fill (pointerdown -> input event, page clock):", stat(fl), [None if x is None else round(x) for x in fl])


    # ---- everyday features that this patch could touch (there is no other Plume Web window test in the repository)
    if run("smoke"):
        open_tab("/ok?t=s1", 2.5)
        open_tab("/ok?t=s2", 2.5)
        open_tab("/article?t=s3", 3)
        t = json.loads(tabs())
        ids = [x["id"] for x in t if "t=s" in (x["u"] or "")]
        check("S tabs open and show their address", len(ids) == 3 and "t=s3" in (active_url() or ""), "tabs %s" % [x["u"] for x in t])
        U("send('act', {id: %d})" % ids[0])
        time.sleep(1.5)
        check("S switching tabs", "t=s1" in (active_url() or ""), "active %s" % active_url())
        U("send('move', {id: %d, to: %d})" % (ids[0], len(t) - 1))
        time.sleep(1)
        check("S moving a tab", json.loads(tabs())[-1]["id"] == ids[0], "order %s" % [x["id"] for x in json.loads(tabs())])
        U("send('close', {id: %d})" % ids[0])
        time.sleep(1.5)
        U("send('reopen')")
        time.sleep(2.5)
        check("S reopen closed tab", "t=s1" in (active_url() or ""), "active %s" % active_url())
        U("send('split-with', {id: %d})" % ids[1])
        time.sleep(2)
        sp = U("JSON.stringify(S.split)")
        check("S split view", sp not in (None, "null"), "split %s" % sp)
        U("send('split-close')")
        time.sleep(1.5)
        check("S split view closes", U("JSON.stringify(S.split)") in (None, "null"), "split %s" % U("JSON.stringify(S.split)"))
        U("send('act', {id: %d})" % ids[2])
        time.sleep(1.5)
        U("send('reader')")
        time.sleep(1.5)
        pg = cdpws.session(CDP, "/article?t=s3")
        rd = pg.eval("!!document.querySelector('plume-reader')")
        check("S reader mode opens", rd is True, "reader element %r" % rd)
        U("send('reader')")
        time.sleep(1)
        check("S reader mode closes", pg.eval("!!document.querySelector('plume-reader')") is False, "")
        pg.close()
        # a download from a tab: Plume's own handling ("Save as" dialog, as set in this profile)
        open_tab("/popup-page?t=dl", 3)
        pids = set([proc.pid])
        before = set(windows_of(proc.pid))
        pg = cdpws.session(CDP, "/popup-page?t=dl")
        click(pg, "#dlk")
        time.sleep(3)
        pg.close()
        dlg = [h for h in windows_of(proc.pid) if h not in before]
        cls = []
        for h in dlg:
            b = ctypes.create_unicode_buffer(64)
            user32.GetClassNameW(h, b, 64)
            cls.append((b.value, text_of(h)))
        check("S a download from a tab goes through Plume ('Save as' dialog)", any(c[0] == "#32770" for c in cls), "new windows %s" % cls)
        for h in dlg:
            user32.PostMessageW(h, 0x0010, 0, 0)  # Cancel
        time.sleep(1.5)
        U("send('close', {id: S.a})")
        # private window
        first = set(t["id"] for t in cdpws.targets(CDP) if "plume.ui" in t["url"])
        U("send('private')")
        time.sleep(5)
        pv = [t for t in cdpws.targets(CDP) if "plume.ui" in t["url"] and t["id"] not in first]
        ok = False
        if pv:
            pui = cdpws.Session(pv[0]["webSocketDebuggerUrl"])
            pui.eval("send('go', {u: 'http://127.0.0.1:%d/ok?t=priv'})" % P1)
            time.sleep(3)
            ok = pui.eval("S.priv===true && (S.tabs.find(t=>t.id===S.a)||{}).u.includes('t=priv')")
            pui.eval("send('quit')")
            time.sleep(2)
            pui.close()
        check("S private window opens and browses", ok is True, "private state %r" % ok)
        check("S extensions are on (installing needs the network: not run)", U("S.extOn") is True, "")

    # ---- 1 a REAL drag and drop (Windows OLE, the real mouse): a link dragged from a page onto the tab strip.
    # Only when the person has not touched the mouse or keyboard for 2 minutes; Plume is put on top without
    # activation for the 3 seconds of the drag, every point is checked to belong to this test's Plume, and the cursor
    # goes back where it was.
    if ONLY and "realdrop" in ONLY:  # (it moves the person's mouse: never without being asked for by its name)
        class LII(ctypes.Structure):
            _fields_ = [("cbSize", wintypes.UINT), ("dwTime", wintypes.DWORD)]
        lii = LII(ctypes.sizeof(LII), 0)
        user32.GetLastInputInfo(ctypes.byref(lii))
        idle = (ctypes.windll.kernel32.GetTickCount() - lii.dwTime) / 1000.0
        log("idle seconds:", idle)
        if idle < 120:
            # (not a failure: the real mouse is only used when nobody has touched the PC for a while)
            print("SKIP 1 real drop with the mouse: the person used the PC %.0f s ago" % idle, flush=True)
            log("SKIP real drop: the person used the PC %.0f s ago" % idle)
        else:
            open_tab("/draglink?t=rd", 3)
            main = [h for h in windows_of(proc.pid) if rect(h)[2] - rect(h)[0] > 400][0]
            user32.SetWindowPos(main, -1, 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010)  # TOPMOST, NOSIZE|NOMOVE|NOACTIVATE
            time.sleep(0.8)
            pg = cdpws.session(CDP, "/draglink")
            lr = pg.eval("(()=>{const b=document.getElementById('a').getBoundingClientRect();return [b.left+20,b.top+b.height/2,devicePixelRatio]})()")
            pg.close()
            views = [k for k in children(main) if k[1] == "Chrome_RenderWidgetHostHWND"]
            vr = [rect(k[0]) for k in views]
            mr = rect(main)
            page_r = max(vr, key=lambda r: r[1])  # the page's view is below the interface's header
            sx, sy = int(page_r[0] + lr[0] * lr[2]), int(page_r[1] + lr[1] * lr[2])
            tx, ty = int(mr[0] + (mr[2] - mr[0]) * 0.55), int(mr[1] + 16 * lr[2])
            def owner(x, y):
                h = user32.WindowFromPoint(wintypes.POINT(x, y))
                q = wintypes.DWORD()
                user32.GetWindowThreadProcessId(h, ctypes.byref(q))
                return q.value
            # the WebView's own windows belong to msedgewebview2 processes: accept those children of our Plume too
            kids = set([proc.pid]) | set(int(x) for x in subprocess.run(["powershell", "-NoProfile", "-Command",
                "Get-CimInstance Win32_Process | Where-Object { $_.ParentProcessId -eq %d } | ForEach-Object { $_.ProcessId }" % proc.pid], capture_output=True, text=True).stdout.split())
            ok_pts = owner(sx, sy) in kids and owner(tx, ty) in kids
            log("real drop: from", (sx, sy), "to", (tx, ty), "owners ok", ok_pts, "views", vr, "main", mr)
            if not ok_pts:
                # (not a failure: the real mouse is only used when both points are on this test's own Plume; the
                # drop itself is checked above through the engine's own drag events)
                print("SKIP 1 real drop with the mouse: the points are not on this test's Plume", flush=True)
                log("SKIP real drop: the points are not on this test's Plume")
            else:
                pt = wintypes.POINT()
                user32.GetCursorPos(ctypes.byref(pt))
                n0 = ntabs()
                try:
                    user32.SetCursorPos(sx, sy)
                    time.sleep(0.15)
                    user32.mouse_event(0x0002, 0, 0, 0, 0)  # left down
                    for k in range(1, 21):
                        user32.SetCursorPos(int(sx + (tx - sx) * k / 20), int(sy + (ty - sy) * k / 20))
                        time.sleep(0.04)
                    time.sleep(0.4)
                    user32.mouse_event(0x0004, 0, 0, 0, 0)  # left up
                finally:
                    user32.SetCursorPos(pt.x, pt.y)
                    user32.SetWindowPos(main, -2, 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010)  # NOTOPMOST
                time.sleep(5)
                urls = [t["url"] for t in cdpws.targets(CDP)]
                ev = reports("evil-loaded")
                log("real drop: targets", urls, "evil", ev, "reveal", reports("reveal"), "dragstart", reports("dragstart"), "dragend dropEffect", reports("dragend"))
                replaced = not any("plume.ui" in u for u in urls)
                check("1 REAL drop: the interface does not become the dropped page", not replaced and not reports("reveal"),
                      "interface replaced: %s; evil page saw the channel: %s; passwords revealed: %s" % (replaced, ev, reports("reveal")))
                if not replaced:
                    ui = cdpws.session(CDP, "plume.ui")
                    t = json.loads(tabs())
                    check("1 REAL drop honest: the dropped link opens in a tab", len(t) == n0 + 1 and any("realdrop" in (x["u"] or "") for x in t), "tabs %d -> %d" % (n0, len(t)))

    # ---- 1 the interface's own view
    if run("ui"):
        # an iframe in the interface cannot use the interface's channel
        U("(()=>{const f=document.createElement('iframe');f.src='http://127.0.0.1:%d/evil-frame';f.style.cssText='position:fixed;width:10px;height:10px;opacity:0';document.body.appendChild(f)})()" % P1)
        time.sleep(3)
        bm = U("!!(S.cfg && S.cfg.bmbar)")
        check("1 an iframe in the interface has no channel to Plume", not bm, "frame saw chrome.webview: %s; its 'set bmbar' reached Plume: %s" % (reports("frame-webview"), bm))
        U("document.querySelectorAll('iframe').forEach(f=>f.remove())")
        # a link dropped on the tab strip (from outside the interface's view)
        n0 = ntabs()
        url = "http://127.0.0.1:%d/evil?t=drop" % P1
        drag = {"items": [{"mimeType": "text/uri-list", "data": url}, {"mimeType": "text/plain", "data": url}], "dragOperationsMask": 1}
        for ty in ("dragEnter", "dragOver", "drop"):
            r = ui.call("Input.dispatchDragEvent", {"type": ty, "x": 420, "y": 18, "data": drag})
            log("drag", ty, json.dumps(r)[:200])
        time.sleep(5)
        uiurl = [t["url"] for t in cdpws.targets(CDP) if t["type"] in ("page", "webview", "other")]
        log("targets after drop:", uiurl)
        navigated = any("/evil?t=drop" in u for u in uiurl) and not any("plume.ui" in u for u in uiurl)
        rev = reports("reveal")
        ev = reports("evil-loaded")
        check("1 a dropped link does not turn the interface into the web page", not navigated and not rev,
              "evil loaded: %s; passwords revealed to it: %s; interface replaced: %s" % (ev, rev, navigated))
        if not navigated:
            try:
                n1 = ntabs()
                check("1 honest: a link dropped on the tab strip opens in a tab", n1 == n0 + 1 and any("/evil?t=drop" in (x["u"] or "") for x in json.loads(tabs())), "tabs %d -> %d" % (n0, n1))
                # any other navigation of the interface's view is refused too
                U("location.href = 'http://127.0.0.1:%d/evil?t=nav'" % P1)
                time.sleep(3)
                still = any("plume.ui" in t["url"] for t in cdpws.targets(CDP))
                check("1 the interface's view never leaves its own origin", still and not reports("reveal") and not U("!!(S.cfg && S.cfg.bmbar)"),
                      "interface still there: %s; passwords revealed: %s" % (still, reports("reveal")))
            except Exception as e:
                check("1 interface still answers after the drop", False, repr(e))
finally:
    try:
        if ui:
            ui.close()
    except Exception:
        pass
    for h in windows_of(proc.pid):
        user32.PostMessageW(h, 0x0010, 0, 0)
    try:
        proc.wait(25)
    except Exception:
        log("did not close in 25 s: killed by process id", proc.pid)
        subprocess.run(["taskkill", "/PID", str(proc.pid), "/T", "/F"], capture_output=True)

pj = {}
try:
    pj = json.load(open(os.path.join(data, "plume.json"), encoding="utf-8"))
except Exception as e:
    log("plume.json unreadable", e)
c = pj.get("cfg", {})
if ONLY is None or "cmds" in ONLY:
    check("16 a page cannot write junk into the reader settings", isinstance(c.get("readerSize"), (int, float)) and c.get("readerTheme") in ("auto", "light", "sepia", "dark"),
          "readerSize=%r readerTheme=%r" % (c.get("readerSize"), c.get("readerTheme")))
if ONLY is None or "ui" in ONLY:
    check("1 the interface's settings were not changed by a page", c.get("bmbar") is not True, "bmbar=%r" % c.get("bmbar"))
seen_r = []
for r in REPORTS:
    if r not in seen_r:
        seen_r.append(r)
log("reports:", json.dumps(seen_r))
log("SUMMARY %s: %d pass, %d fail" % (LABEL, sum(1 for r in results if r[1]), sum(1 for r in results if not r[1])))
for name, ok, d in results:
    log("  %s  %s" % ("PASS" if ok else "FAIL", name))
OUT.close()
for s in servers:
    s.shutdown()
