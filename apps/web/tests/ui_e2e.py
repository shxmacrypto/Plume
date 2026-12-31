# -*- coding: utf-8 -*-
"""Plume Web: what the interface and page.js do together with the program. The real window, on a throwaway profile for each part: see
tabs_e2e.py, whose tools it uses (debug port and pages on 127.0.0.1 only, every other host resolves to nothing).
  G  the settings a page is told about: its own site only, whatever it prepared before
  V  saved passwords in two windows: the same list, a login named by what it is, saved from the bar, copied then cleared
     (needs a build with --features test-hook: what would be copied is written in a file, the clipboard is not touched)
  D  dark mode on every site: a page already dark is left alone, whatever says so
  F  the whole history is searched
  M  right click in the fields of the interface and on links: cut, copy, paste, "Paste and go", "Copy clean link" (test-hook build: the lines
     of the menu are written in a file, the line to choose is read from another, no menu shows)
  O  where addresses open: Ctrl, Shift, middle button, Alt+Enter, a whole folder; links opened behind stay in their order
  I  the whole page saved as a picture
  N  the engine refuses to make a page: asked again by itself, then a bar offers it (test-hook build)
    python ui_e2e.py <plume.exe> [letters]      -> %TEMP%\\plume-tabs-e2e\\<time>\\result.txt
"""
import json, os, struct, sys, time
import tabs_e2e as T
from tabs_e2e import BODY, Plume, check, click, log, on_page, url, wait_for

# ---------- G ----------
# a window that keeps its object from the empty document to the first page of the same site: what is put there meanwhile stays
BODY["/prep"] = """<button id=b style='display:block;width:200px;height:40px'>open</button><script>
window.got = [];
function prepare(w, name, kind) {
  const say = (v) => got.push(name + ' ' + kind + ' ' + v);
  w.__mark = name + kind;
  if (kind === 'set') Object.defineProperty(w, '__plumeCfg', { configurable: true, set(v) { say(JSON.stringify(v)); }, get() {} });
  if (kind === 'own') w.__plume = { apply() { say(JSON.stringify(w.__plumeCfg)); } };
  if (kind === 'hooks') {
    const see = (o, k) => { const was = o[k]; o[k] = function () { try { say(k + JSON.stringify([this, ...arguments])); } catch {} return was.apply(this, arguments); }; };
    for (const k of ['indexOf', 'some', 'includes', 'find']) see(w.Array.prototype, k);
    for (const k of ['endsWith', 'replace', 'toLowerCase', 'split']) see(w.String.prototype, k);
    see(w.Object, 'keys');
    w.Error.prepareStackTrace = (e, s) => { say(s.map((c) => { try { return String(c.getFunction()); } catch { return ''; } }).join(' ')); return ''; };
  }
  return () => { try { got.push('kept ' + name + ' ' + kind + ' ' + (w.__mark === name + kind)); say(JSON.stringify(w.__plumeCfg || null)); } catch (e) { say(e.message); } };
}
const KINDS = ['set', 'own', 'hooks'];
for (const kind of KINDS) {
  const f = document.createElement('iframe'); document.body.append(f);          // empty first, its page later
  f.onload = prepare(f.contentWindow, 'later', kind); f.src = '/inside';
  const g = document.createElement('iframe'); g.src = '/inside'; document.body.append(g);  // its page is on its way
  g.onload = prepare(g.contentWindow, 'atonce', kind);
}
b.onclick = () => { const kind = KINDS.shift(), w = open('/inside?' + kind); if (w) setTimeout(prepare(w, 'opened', kind), 4000); };
</script>"""


def part_g():
    p = Plume("config", {"custom.json": {"secret-css.example": {"css": "body{color:red}", "js": "1", "on": True}, "127.0.0.1:%d" % T.P1: {"css": "h1{color:rgb(1, 2, 3)}", "js": "", "on": True}}},
              allow=["secret-allow.example"], dark=["secret-dark.example"], light=[], peek=True, peekSites=["secret-peek.example"], customCss=True, ccMode="cssjs").start()
    p.go(url("/prep"))
    for _ in range(3):
        click("/prep", "#b")
        p.js("send('act',{id:S.tabs[0].id})")
        time.sleep(1)
    wait_for(lambda: on_page("/prep", "got.filter(x=>x.startsWith('kept')).length") == 9, 20)
    got = on_page("/prep", "got")
    check("G0 honest: the prepared window is kept", any(g.startswith("kept") and g.endswith("true") for g in got), [g for g in got if g.startswith("kept")])
    leaks = [g[:300] for g in got if "secret" in g]
    check("G1 nothing about other sites is seen", not leaks, leaks[:3] or got)
    check("G2 the site's own CSS is there", on_page("/prep", "getComputedStyle(document.querySelector('h1')).color") == "rgb(1, 2, 3)")
    p.quit()


# ---------- V ----------
BODY["/login"] = """<form action=/in><input id=u type=text name=username autocomplete=username style='display:block;width:300px;height:40px'><input id=p type=password
 style='display:block;width:300px;height:40px'><button id=b style='width:200px;height:40px'>in</button></form>"""


def part_v():
    clip = os.path.join(T.ROOT, "clipboard.txt")
    os.environ["PLUME_TEST_CLIPBOARD"] = clip
    copied = lambda: [json.loads(x) for x in open(clip, encoding="utf-8")] if os.path.exists(clip) else []
    a = Plume("vault").start()
    a.go(url("/one"))
    a.send("vault-create", pw="master password 1")
    wait_for(lambda: a.js("S.vault.unlocked"))
    for o, u in (("https://one.example", "ann"), ("https://two.example", "bob"), ("https://three.example", "cat")):
        a.send("vault-add", o=o, u=u, p="pw of " + u)
    b = a.window("window")
    names = lambda w: w.js("SET.P.map(x=>x.u).join()")
    b.send("vault-list")
    check("V0 honest: both windows list the three logins", (names(a), names(b)) == ("ann,bob,cat",) * 2, (names(a), names(b)))
    b.js("window.__old=JSON.parse(JSON.stringify(SET.P)); window.__r=[]; (o=>{window.R=(i,x)=>{__r.push(x);o(i,x)}})(window.R)")
    a.js("SET.P.slice(0,1).forEach(({i,o,u,s})=>{for(let k=0;k<3;k++)send('vault-del',{i,o,u,s})})")
    wait_for(lambda: names(a) == names(b) == "bob,cat", 8)
    time.sleep(1.5)  # (time for the two others to do harm)
    check("V1 the same deletion three times takes one login", names(a) == "bob,cat", names(a))
    check("V2 the other window shows the new list by itself", names(b) == "bob,cat", names(b))
    b.js("for(const c of ['vault-reveal','vault-copy','vault-del']){const {i,o,u,s}=__old[0];send(c,{i,o,u,s})}")
    time.sleep(1.5)
    check("V3 a row of the former list shows, copies and deletes nothing", (b.js("__r.length"), copied(), names(a)) == (0, [], "bob,cat"), (b.js("__r"), copied(), names(a)))
    b.js("{const {i,o,u,s}=SET.P[0];send('vault-reveal',{i,o,u,s});send('vault-copy',{i,o,u,s})}")
    time.sleep(1.5)
    check("V4 the row on screen does", b.js("__r.join()") == "pw of bob" and [(c.get("text"), c.get("secret")) for c in copied()] == [("pw of bob", True)], copied())
    check("V5 the copy is cleared after 30 s", wait_for(lambda: "cleared" in copied()[-1], 40), copied())
    # saved from the bar, both lists already shown
    a.go(url("/login"))
    for sel, text in (("#u", "dan"), ("#p", "pw of dan")):
        click("/login", sel, text)
    click("/login", "#b")
    bar = wait_for(lambda: "save" in a.js("JSON.stringify(S.info||null)"))
    a.send("info", a="save")
    check("V6 a login saved from the bar is in the lists", bar and (names(a), names(b)) == ("bob,cat,dan",) * 2, (names(a), names(b)))
    b.send("vault-lock")
    check("V7 locked in one window: empty in both", (names(a), names(b), a.js("S.vault.unlocked")) == ("", "", False), (names(a), names(b)))
    a.js("copyText('144',['calc-copied'])")
    time.sleep(1)
    check("V8 a result is copied as it is", copied()[-1] == {"fmt": 13, "len": 8, "text": "144", "secret": False}, copied()[-1])
    a.js("send('go',{u:%s})" % json.dumps(url("/one")))
    time.sleep(2)
    a.js("FX.click['qr-copy']()")
    time.sleep(1)
    check("V9 a QR code is copied as a picture", copied()[-1]["fmt"] == 8 and copied()[-1]["len"] > 10000, copied()[-1])
    a.quit()


# ---------- D ----------
BODY["/html-dark"] = "<style>html{background:#111}h1{color:#eee}</style>"
BODY["/scheme-dark"] = "<style>:root{color-scheme:dark}</style>"
BODY["/moving-dark"] = "<style>html{background:#111;transition:background-color 2s}h1{color:#eee}</style>"
BODY["/body-dark"] = "<style>body{background:#111;color:#eee}</style>"
BODY["/white"] = ""


def part_d():
    p = Plume("dark", darkAll=True).start()
    for path, turned in (("/html-dark", False), ("/scheme-dark", False), ("/moving-dark", False), ("/body-dark", False), ("/white", True)):
        p.go(url(path))
        f = on_page(path, "getComputedStyle(document.documentElement).filter")
        check("D %s is %s" % (path, "turned dark" if turned else "left alone"), ("invert" in f) == turned, f)
    p.quit()


# ---------- F ----------
def part_f():
    hist = [{"u": "https://old.example/%d" % n, "t": "Page number %d" % n, "f": "", "n": 1.7e12 - n, "c": 1} for n in range(1000)]
    p = Plume("history", {"plume.json": {"history": hist}}).start()
    shown = lambda: json.loads(p.js("JSON.stringify([...document.querySelectorAll('#ov [data-hrm]')].map(x=>x.dataset.hrm))"))
    p.js("openPanel('hist')")
    time.sleep(1)
    check("F0 honest: the window knows the latest pages only", p.js("H.length") == 400, p.js("H.length"))
    p.js("{const f=document.querySelector('#ov .search');f.focus();f.value='number 900';f.dispatchEvent(new Event('input',{bubbles:true}))}")
    check("F1 an older page is found", wait_for(lambda: shown() == ["https://old.example/900"]), shown())
    p.js("document.querySelector('#ov [data-hrm]').click()")
    time.sleep(1.5)
    check("F2 and removed", shown() == [] and p.js("document.querySelector('#ov .search').value") == "number 900", shown())
    p.quit()
    left = [h["u"] for h in p.read("plume.json")["history"]]
    check("F3 on the disk too, alone", len(left) == 999 and "https://old.example/900" not in left, len(left))


# ---------- M ----------
BODY["/links"] = "".join("<a id=l%d href='%s' style='display:block;width:300px;height:30px'>link</a>" % (i, u) for i, u in enumerate(
    ("/in?id=7&fbclid=abc#x", "/plain?id=7", "/third")))


def mouse(s, x, y, button="left", mods=0):
    for ty in ("mousePressed", "mouseReleased"):
        s.call("Input.dispatchMouseEvent", {"type": ty, "x": x, "y": y, "button": button, "clickCount": 1, "modifiers": mods})


def on(p, sel, button="left", mods=0):
    """A real click on what `sel` names in the interface."""
    r = p.js("(()=>{const b=document.querySelector(%s).getBoundingClientRect();return [b.left+b.width/2,b.top+b.height/2]})()" % json.dumps(sel))
    mouse(p.s, r[0], r[1], button, mods)
    time.sleep(1.2)


def part_m():
    menu, clip, paste = (os.path.join(T.ROOT, n) for n in ("menu.txt", "clip-m.txt", "paste.txt"))
    os.environ.update(PLUME_TEST_MENU=menu, PLUME_TEST_CLIPBOARD=clip, PLUME_TEST_PASTE=paste)
    pick = lambda s: open(menu[:-4] + ".pick", "w", encoding="utf-8").write(s)
    menus = lambda: [json.loads(x) for x in open(menu, encoding="utf-8")] if os.path.exists(menu) else []
    last = lambda: [x[1] if x[0] not in BASE else x[0] for x in menus()[-1]] if menus() else []
    copied = lambda: [json.loads(x)["text"] for x in open(clip, encoding="utf-8")] if os.path.exists(clip) else []
    p = Plume("menus").start()
    p.go(url("/one?utm_source=x&id=1"))
    pick("")
    on(p, "#q", "right")
    check("M1 in the address bar, no copied text: what edits it, and the address without its codes",
          last() == ["cut", "copy", "Copy clean link", "paste", "selectAll"] and p.js("mode") == "omni", last())
    pick("Copy clean link")
    on(p, "#q", "right")
    check("M2 the clean address is copied", copied() == [url("/one?id=1")], copied())
    open(paste, "w", encoding="utf-8").write("  " + url("/two") + "\r\n")
    pick("Paste and go")
    on(p, "#q", "right")
    check("M3 Paste and go: next to Paste, opens it in this tab", "Paste and go" in last() and last()[last().index("Paste and go") - 1] == "paste"
          and wait_for(lambda: p.paths() == ["/two"]) and p.js("mode") is None, (last(), p.paths(), p.js("mode")))
    pick("")
    p.js("openPanel('set')")
    time.sleep(1)
    p.s.call("Page.captureScreenshot", {"format": "jpeg"})  # (nobody looks at the window: it only takes its new size with a frame)
    wait_for(lambda: p.js("innerHeight") > 300)
    n = len(menus())
    on(p, "#sname", "right")
    check("M4 another field: no Paste and go", len(menus()) == n + 1 and "paste" in last() and "Paste and go" not in last(), last())
    n = len(menus())
    p.js("setMode(null)")
    on(p, ".tab", "right")
    check("M5 elsewhere: the menu of Plume alone", len(menus()) == n and p.js("mode") == "ctx", (len(menus()) - n, p.js("mode")))
    p.js("setMode(null)")
    p.go(url("/links"))
    enter = "document.querySelector('#q').dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true,isComposing:%s}))"
    p.js("q.focus();q.value=%s;" % json.dumps(url("/ime")) + enter % "true")
    time.sleep(1.5)
    check("M7 Enter that ends a word written with an input method does not open it", p.paths() == ["/links"], p.paths())
    p.js("q.focus();q.value=%s;" % json.dumps(url("/ime")) + enter % "false")
    check("M8 the next Enter does", wait_for(lambda: p.paths() == ["/ime"]), p.paths())
    p.go(url("/links"))
    got = []
    for i in (0, 1):
        s = T.cdpws.session(T.CDP, "/links")
        mouse(s, 100, on_page("/links", "l%d.getBoundingClientRect().top" % i) + 10, "right")
        s.close()
        time.sleep(1)
        got.append(last())
    at = got[0].index("copyLinkLocation") if "copyLinkLocation" in got[0] else -9
    check("M6 a link of a page: under Copy link, only when there is something to take out", got[0][at + 1:at + 2] == ["Copy clean link"] and "Copy clean link" not in got[1], got)
    p.quit()
    for k in ("PLUME_TEST_MENU", "PLUME_TEST_PASTE"):
        os.environ.pop(k)


BASE = ("-", "undo", "redo", "cut", "copy", "paste", "selectAll", "copyLinkLocation")


# ---------- O ----------
def part_o():
    marks = [{"u": url("/" + n), "t": n, "f": ""} for n in ("fa", "fb", "fc")] + [{"u": url("/" + n), "t": n, "f": "", "d": "Dir"} for n in ("d1", "d2", "d3", "d4")]
    p = Plume("open", {"plume.json": {"bookmarks": marks}}).start()
    tile = lambda n: ".tile[data-u$='/%s'] .tgo" % n
    first = p.js("S.a")
    for n in ("fa", "fb"):
        on(p, tile(n), mods=2)
    on(p, tile("fc"), "middle")
    check("O1 Ctrl or the middle button: behind, in the order of the clicks", p.paths() == ["", "/fa", "/fb", "/fc"] and p.js("S.a") == first, (p.paths(), p.js("S.a"), first))
    on(p, tile("fa"), mods=2 | 8)
    check("O2 Ctrl+Shift: in front", path(p) == "/fa" and p.js("S.a") != first, p.paths())
    p.js("send('act',{id:%d})" % first)
    time.sleep(1)
    had = [t["id"] for t in p.uis()]
    on(p, tile("fb"), mods=8)
    new = wait_for(lambda: [t for t in p.uis() if t["id"] not in had], 20)
    w = T.Ui(new[0]) if new else None
    check("O3 Shift: in a window of its own", w and wait_for(lambda: w.paths() == ["/fb"]) and p.js("S.a") == first, w and w.paths())
    if w:
        w.js("send('close',{id:S.a})")
    time.sleep(1)
    p.js("send('open-all',{l:%s})" % json.dumps([url("/d%d" % i) for i in (1, 2, 3, 4)]))
    time.sleep(3)
    ps = p.paths()
    check("O4 a folder: the first in front, the others in their order", path(p) == "/d1" and ps[ps.index("/d1"):][:4] == ["/d1", "/d2", "/d3", "/d4"], ps)
    # the address bar: Alt+Enter
    n = len(ps)
    on(p, "#q")
    p.s.call("Input.insertText", {"text": url("/alt")})
    for ty in ("keyDown", "keyUp"):
        p.s.call("Input.dispatchKeyEvent", {"type": ty, "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13, "modifiers": 1})
    check("O5 Alt+Enter: in a new tab, the bar is left", wait_for(lambda: path(p) == "/alt") and len(p.tabs()) == n + 1 and p.js("mode") is None
          and p.js("document.activeElement.id") != "q", (p.paths(), p.js("mode")))
    # a suggestion with the middle button: behind, the list stays
    on(p, "#q")
    p.s.call("Input.insertText", {"text": "fc"})
    time.sleep(1)
    row = p.js("[...document.querySelectorAll('#sug .row')].findIndex(r=>r.textContent.includes('fc')&&items[+r.dataset.i]?.u.startsWith('http://127')&&items[+r.dataset.i].u.endsWith('/fc'))")
    a = p.js("S.a")
    on(p, "#sug .row[data-i='%d']" % row, "middle")
    check("O6 a suggestion with the middle button: behind", row > 0 and p.js("S.a") == a and p.paths().count("/fc") == 2 and p.js("mode") == "omni", (row, p.paths(), p.js("mode")))
    p.js("setMode(null)")
    # links of a page
    p.go(url("/links"))
    s = T.cdpws.session(T.CDP, "/links")
    for i in range(3):
        mouse(s, 100, s.eval("l%d.getBoundingClientRect().top" % i) + 10, mods=2)
        time.sleep(1)
    s.close()
    ps = p.paths()
    k = ps.index("/links")
    check("O7 links opened behind from a page: in the order of the clicks", ps[k:k + 5] == ["/links", "/fc", "/in", "/plain", "/third"], ps)
    # opened behind: loaded all the same, then left asleep
    p.js("send('close-others',{id:S.a})")
    for _ in range(8):
        p.js("send('open',{u:%s,how:'behind'})" % json.dumps(url("/ticks")))
        time.sleep(0.2)
    titles = lambda: [t["t"] for t in p.tabs() if "/ticks" in t["u"]]
    check("O9 pages opened behind load to their end", wait_for(lambda: titles() == ["ticks"] * 8, 15), titles())
    time.sleep(6)
    n = T.HITS.count("/tick")
    time.sleep(3)
    check("O10 then they are asleep", n > 0 and T.HITS.count("/tick") - n <= 1, (n, T.HITS.count("/tick") - n))
    # what is typed says what Enter will do
    said = lambda s: p.js("suggest(%s).find(x=>!x.calc&&!x.kw).sub===t('q.go')" % json.dumps(s))
    got = [said(s) for s in ("C:\\a.html", "a.example/x?u=https://b.example", "3.14", "Failed: https://a.example/x", "somebody@a.example")]
    check("O8 the first line says open or search, as Plume then does", got == [True, True, False, False, False], got)
    p.quit()


BODY["/ticks"] = "<script>setInterval(()=>fetch('/tick'),500)</script>"


def path(p):
    return next(T.path_of(t["u"]) for t in p.tabs() if t["id"] == p.js("S.a"))


# ---------- I ----------
BODY["/long"] = "<style>body{margin:0}h1{display:none}</style><div style='height:6000px;background:#0000ff'></div><img loading=lazy src='/pic.svg' width=400 height=300 style='display:block'><div style='height:200px;background:#00ff00'></div>"
BODY["/endless"] = "<div style='height:60000px;background:#ff0000'></div>"


def part_i():
    out = os.path.join(T.ROOT, "saved")
    p = Plume("picture", expAsk=False, expDir=out).start()
    p.js("window.__done=[]; (o=>{window.expDone=(r)=>{__done.push(r);o(r)}})(window.expDone)")
    for n, name in enumerate(("/long", "/endless")):
        p.go(url(name))
        p.js("FX.act['exp-png']()")
        r = wait_for(lambda: p.js("__done[%d]" % n), 40) or {}
        ratio = on_page(name, "devicePixelRatio")
        head = open(r["path"], "rb").read(24) if r.get("ok") else b""
        w, h = struct.unpack(">II", head[16:24]) if head[:4] == b"\x89PNG" else (0, 0)
        want = 6500 * ratio if n == 0 else 16384
        check("I%d the picture of %s: %s" % (n + 1, name, "the whole page" if n == 0 else "as much as can be, and it is said"),
              abs(h - want) <= (ratio * 2 if n == 0 else 32) and h <= 16384 and bool(r.get("cut")) == (n == 1) and w > 300, (r, w, h, ratio))
        try:
            from PIL import Image
        except ImportError:
            continue
        if n == 0 and h:
            im = Image.open(r["path"]).convert("RGB")
            px = [im.getpixel((20, int(y * ratio))) for y in (10, 5990, 6150, 6400)]
            check("I3 from its top to its end, the late picture too", px == [(0, 0, 255), (0, 0, 255), (255, 0, 255), (0, 255, 0)], px)
        log("  message:", p.js("$('toast').textContent"))
    p.quit()


# ---------- N ----------
def part_n():
    T.ROOT and os.environ.update(PLUME_TEST_VIEWS=os.path.join(T.ROOT, "views.txt"))
    front = lambda p: (p.js("(S.tabs.find(t=>t.id===S.a)||{}).t"), p.js("(S.info||{}).k||''"))
    os.environ["PLUME_TEST_NOVIEW"] = "2"
    p = Plume("refused").start()
    p.js("send('open',{u:%s})" % json.dumps(url("/one")))
    check("N1 a page the engine refuses twice comes by itself", wait_for(lambda: front(p) == ("one", ""), 15), front(p))
    p.js("send('open',{u:%s,how:'behind'})" % json.dumps(url("/two")))
    check("N2 the next one is not touched", wait_for(lambda: "two" in [t["t"] for t in p.tabs()], 15), p.tabs())
    p.quit()
    os.environ["PLUME_TEST_NOVIEW"] = "4"
    p = Plume("refused4").start()
    p.js("send('open',{u:%s})" % json.dumps(url("/one")))
    check("N3 refused four times: a bar offers it", wait_for(lambda: front(p)[1] == "noview", 25), front(p))
    p.send("info", a="reload")
    check("N4 the page comes with its button, and the bar goes", wait_for(lambda: front(p) == ("one", ""), 15), front(p))
    p.quit()
    os.environ["PLUME_TEST_NOVIEW"] = "0"


if __name__ == "__main__":
    T.run(sys.argv[2] if len(sys.argv) > 2 else "GVDFMOIN", globals())
