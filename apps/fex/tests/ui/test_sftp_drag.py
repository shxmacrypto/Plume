import json, os, shutil, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fex
from fex import *

# Items of an SFTP server dragged inside the window onto a folder of this PC (another tab, a folder pinned in the
# side bar) are downloaded there. Dropped back on the server, or outside the window: nothing happens. Same server
# as test_sftp.py (Git for Windows' sftp-server.exe through Windows' sftp.exe, no network, no password).
GIT = r"C:\Program Files\Git"
SERVER = r"C:\PROGRA~1\Git\usr\lib\ssh\sftp-server.exe"
CLIENT = os.path.join(os.environ.get("SystemRoot", r"C:\Windows"), "System32", "OpenSSH", "sftp.exe")
check = Checks()
if not (os.path.isfile(SERVER) and os.path.isfile(CLIENT)):
    print("SKIP: needs Windows' sftp.exe and the sftp-server.exe of Git for Windows")
    check.done()
    sys.exit(0)

d = fixture("fixture-sftp-drag")
with open(os.path.join(d, "Alpha", "Inner", "deep.bin"), "wb") as f:
    f.write(b"x" * 1000)
local = os.path.join(fex.OUT, "sftp-drag")
shutil.rmtree(local, ignore_errors=True)
to_tab, to_pin = os.path.join(local, "to-tab"), os.path.join(local, "to-pinned")
os.makedirs(to_tab)
os.makedirs(to_pin)
prof = os.path.join(fex.OUT, "prof-sftp-drag")
shutil.rmtree(prof, ignore_errors=True)
os.makedirs(prof)
with open(os.path.join(prof, "settings.json"), "w", encoding="utf-8") as f:
    json.dump({"sort": "name", "sort_asc": True, "pinned": [to_pin]}, f)


def seen(path):
    p = os.path.abspath(path).replace("\\", "/")
    return "/" + p[0].lower() + p[2:]


URL = "sftp://test@local" + seen(d)
env = {"PLUME_FEX_SFTP_DIRECT": SERVER, "PATH": os.path.join(GIT, "usr", "bin") + os.pathsep + os.environ.get("PATH", "")}
x = Fex(to_tab, port=47835, profile="prof-sftp-drag", fresh=False, env=env)


def ready(pred=lambda s: True, what="ready", timeout=20):
    return x.wait(lambda s: s["load"] == "ready" and not s["stale"] and not s["busy"] and pred(s), timeout=timeout, what=what)


def row(name):
    return "Row(%d)" % x.state()["visible"].index(name)


def until(pred, timeout=15):
    end = time.time() + timeout
    while time.time() < end:
        if pred():
            return True
        time.sleep(0.1)
    return False


def everything_local():
    return sorted(os.path.relpath(os.path.join(r, n), local) for r, ds, fs in os.walk(local) for n in ds + fs)


try:
    ready(what="the local folder")
    # a second tab connects to the server: the first one still shows a folder of this PC
    x.key(L("T"), ctrl=True)
    x.cmd("menu", choose="Connect to a server (SFTP, beta)…"); x.click("More")
    x.wait(lambda s: s["sheet"], what="connect dialog")
    until(lambda: any(h["id"] == "SheetOk" for h in x.cmd("hits")), 5)
    x.edit("test@local"); x.click("SheetOk")
    ready(lambda s: s["loc"].startswith("sftp://test@local/") and s["sheet"] is None, "connected")
    x.key(ord("L"), ctrl=True); x.edit(URL); x.editkey(VK["ENTER"])
    s = ready(lambda s: s["loc"] == URL, "the fixture on the server")
    check("two tabs: this PC, then the server", [t["loc"] for t in s["tabs"]] == [to_tab, URL] and s["cur"] == 1, s["tabs"])

    # one file onto the other tab
    x.mouse("down", row("notes.md"))
    x.mouse("move", x=s["lay"]["list"][0] + 200, y=s["lay"]["list"][1] + 200)
    s = x.state()
    check("the drag starts from a server item", s["drag"] == "Download", s["drag"])
    check("over the server's own list: nowhere to drop", s.get("drop_hl") is None, s.get("drop_hl"))
    x.mouse("move", "Tab(0)")
    s = x.state()
    check("over the tab of a folder of this PC: it is the target", s["drag"] == "Download" and s.get("drop_hl") == "Tab(0)", s.get("drop_hl"))
    x.shot("sftp-drag-to-tab")
    x.mouse("up", "Tab(0)")
    got = os.path.join(to_tab, "notes.md")
    ok = until(lambda: os.path.isfile(got) and os.path.getsize(got) == 1234)
    check("dropped on the tab: the file is downloaded into that folder", ok, everything_local())
    s = ready(lambda s: s["toast"] and "to-tab" in s["toast"], "download message")
    check("a message says where it went, the server tab stays shown", s["cur"] == 1 and s["loc"] == URL and s["drag"] == "None", s["toast"])

    # a folder and a file together onto the pinned folder of the side bar
    x.click(row("Alpha")); x.click(row("a2.txt"), ctrl=True)
    k = s["nav"].index("to-pinned")
    x.mouse("down", row("Alpha"))
    x.mouse("move", "Nav(%d)" % k)
    check("over the pinned folder: it is the target", x.state().get("drop_hl") == "Nav(%d)" % k, x.state().get("drop_hl"))
    x.mouse("up", "Nav(%d)" % k)
    deep = os.path.join(to_pin, "Alpha", "Inner", "deep.bin")
    ok = until(lambda: os.path.isfile(deep) and os.path.isfile(os.path.join(to_pin, "a2.txt")) and os.path.isfile(os.path.join(to_pin, "Alpha", "inside.txt")))
    check("the selection dropped on a pinned folder: a folder with everything inside, and a file", ok, everything_local())
    check("... the file whole", ok and os.path.getsize(os.path.join(to_pin, "a2.txt")) == 2000)
    ready(what="idle after the second download")

    # back on the server, on the server's side bar entry, outside the window: nothing is downloaded
    before = everything_local()
    k = x.state()["nav"].index("test@local")
    for where in ({"id": row("Gamma")}, {"id": "List"}, {"id": "Nav(%d)" % k}, {"x": -60, "y": 40}):
        x.mouse("down", row("a10.txt"))
        x.mouse("move", **where)
        x.mouse("up", **where)
    time.sleep(2)
    s = x.state()
    check("dropped on the server, its entry in the side bar or outside: nothing is downloaded", everything_local() == before and not s["busy"],
          sorted(set(everything_local()) - set(before)))
    check("... and nothing changed on the server", sorted(os.listdir(d)) == sorted(["Alpha", "beta", "Gamma", ".secret", "a1.txt", "a2.txt", "a10.txt", "data.json", "notes.md", "photo.png", "Zed.bin"]),
          sorted(os.listdir(d)))
    check("the drag is over", s["drag"] == "None", s["drag"])
finally:
    x.close()
check.done()
