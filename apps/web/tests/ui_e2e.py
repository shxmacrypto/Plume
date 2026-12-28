# -*- coding: utf-8 -*-
"""Plume Web: what the interface and page.js do together with the program. The real window, on a throwaway profile for each part: see
tabs_e2e.py, whose tools it uses (debug port and pages on 127.0.0.1 only, every other host resolves to nothing).
  G  the settings a page is told about: its own site only, whatever it prepared before
  V  saved passwords in two windows: the same list, a login named by what it is, saved from the bar, copied then cleared
     (needs a build with --features test-hook: what would be copied is written in a file, the clipboard is not touched)
  D  dark mode on every site: a page already dark is left alone, whatever says so
  F  the whole history is searched
    python ui_e2e.py <plume.exe> [letters]      -> %TEMP%\\plume-tabs-e2e\\<time>\\result.txt
"""
import json, os, sys, time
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
    time.sleep(1.5)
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


if __name__ == "__main__":
    T.run(sys.argv[2] if len(sys.argv) > 2 else "GVDF", globals())
