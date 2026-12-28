import os, shutil, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from fex import *

# Folders that take long to answer (a server that is far away or switched off): one background read at a time, whose
# answer is shown; the window never waits; what the person does meanwhile comes first. The slowness is made by the test
# build, from a list that this script writes (PLUME_FEX_TEST_SLOW).

d = fixture("fixture-slow")
alpha, beta, gamma = (os.path.join(d, n) for n in ("Alpha", "beta", "Gamma"))
os.makedirs(os.path.join(gamma, "Deep", "Deeper"))
SLOW = os.path.join(OUT, "slow-folders.txt")


def slow(*pairs):
    with open(SLOW + ".new", "w", encoding="utf-8") as f:
        f.writelines("%d|%s\n" % p for p in pairs)
    os.replace(SLOW + ".new", SLOW)


def timed(what):
    """What a call takes, in seconds: the window answers only when its thread is free."""
    t0 = time.time()
    what()
    x.state()
    return time.time() - t0


def address(text):
    x.key(L("L"), ctrl=True)
    x.edit(text)
    return timed(lambda: x.editkey(VK["ENTER"]))


def right_click_bar():
    """The menu of the address bar: at its right end, the middle may be a folder of a long path."""
    r = [h["rect"] for h in x.cmd("hits") if h["id"] == "Address"][0]
    x.cmd("menu", choose=None)
    x.mouse("click", x=r[0] + r[2] - 6, y=r[1] + r[3] / 2, button="right")


slow()
x = Fex(d, port=47836, env={"PLUME_FEX_TEST_SLOW": SLOW, "PLUME_SUITE_LANG": "en"})
check = Checks()
try:
    x.wait()
    x.cmd("active", on=True)
    # ───────── a tab
    slow((900, d))
    for _ in range(8):
        x.cmd("active", on=True)  # (coming back to the window reads the folder again)
        time.sleep(0.1)
    with open(os.path.join(d, "a-late.txt"), "wb") as f:
        f.write(b"late")
    x.cmd("active", on=True)
    s = x.wait(lambda s: "a-late.txt" in s["visible"], timeout=6, what="the new file of the slow folder")
    check("a slow folder shows its new file", s["load"] == "ready")
    check("it was read once at a time", s["most_reading"] == 1, s["most_reading"])
    slow((3000, d))
    x.cmd("active", on=True)
    time.sleep(0.2)
    slow((3000, os.path.join(d, "nothing")))
    t0 = time.time()
    s = x.nav(beta)
    check("another folder opens at once meanwhile (%.2f s)" % (time.time() - t0), s["loc"] == beta and time.time() - t0 < 1.5, s["loc"])
    time.sleep(3.2)
    check("the late answer changes nothing", x.state()["loc"] == beta and x.state()["rows"] == 0, x.state()["visible"])
    slow()
    x.nav(d)
    # ───────── a mini panel, slower than the time between two looks at it (it is looked at while the window is active,
    # which the drawing asks Windows for: hence the repeated "active")
    x.mouse("click", "Row(%d)" % x.names().index("Alpha"), button="right", ctrl=True)
    s = x.wait(lambda s: s["panels"] and s["panels"][0]["ready"], what="mini panel")
    slow((2000, alpha))
    for _ in range(4):
        x.cmd("active", on=True)
        time.sleep(0.3)
    with open(os.path.join(alpha, "late.txt"), "wb") as f:
        f.write(b"late")
    for _ in range(4):
        x.cmd("active", on=True)
        time.sleep(0.3)
    s = x.wait(lambda s: "late.txt" in s["panels"][0]["rows"], timeout=12, what="the new file of the slow panel")
    check("a panel on a slow folder shows its new file", s["panels"][0]["ready"], s["panels"])
    check("it was read once at a time too", s["most_reading"] == 1, s["most_reading"])
    x.click("PanelClose(%d)" % s["panels"][0]["id"])
    slow()
    # ───────── the address bar
    away = os.path.join(d, "away")
    slow((1500, away))
    took = address(os.path.join(away, "nothing"))
    check("an address that does not answer does not hold the window (%.2f s)" % took, took < 0.7, took)
    s = x.wait(lambda s: s["toast"], timeout=5, what="the message")
    check("it is said not to be found once we know", "away" in s["toast"] and s["loc"] == d, s["toast"])
    slow()
    address(os.path.join(alpha, "inside.txt"))
    s = x.wait(lambda s: s["loc"] == alpha and s["load"] == "ready" and not s["stale"], what="the folder of the file")
    check("the address of a file opens its folder, the file selected", s["sel"] == ["inside.txt"], s["sel"])
    x.nav(d)
    slow((1200, gamma))
    address(gamma)
    x.nav(beta)
    time.sleep(1.8)
    check("an answer that comes after the person went elsewhere is dropped", x.state()["loc"] == beta, x.state()["loc"])
    slow()
    # ───────── the open folder disappears, and its parents take long to answer
    x.nav(os.path.join(gamma, "Deep", "Deeper"))
    slow((1200, gamma))
    shutil.rmtree(os.path.join(gamma, "Deep"))
    longest, end = 0, time.time() + 15
    while x.state()["loc"] != gamma and time.time() < end:
        longest = max(longest, timed(lambda: None))
        time.sleep(0.03)
    s = x.wait(lambda s: s["load"] == "ready" and not s["stale"], what="the parent")
    check("a folder that disappeared: the first parent that is there", s["loc"] == gamma, s["loc"])
    check("the window answers meanwhile (%.2f s at most)" % longest, longest < 0.7, longest)
    slow()
    # ───────── the free space of the status bar
    s = x.nav(d)
    check("the free space of the drive is known", s["free"], s["free"])
    x.cmd("forget_free")
    s = x.wait(lambda s: s["free"], timeout=8, what="the free space")
    check("it is read again with the folder, without F5", s["free"] > 0, s["free"])
    # ───────── copying an address
    right_click_bar()
    check("a folder has an address to copy", "Copy address" in x.cmd("menu_last"), x.cmd("menu_last"))
    x.nav("pc")
    right_click_bar()
    check("This PC has none", "Copy address" not in x.cmd("menu_last"), x.cmd("menu_last"))
finally:
    x.close()
check.done()
