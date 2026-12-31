import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from fex import *

# Many tabs: they get narrower, then the row scrolls (wheel, Ctrl+Tab). Never does a tab lie over the buttons of the window,
# "+" stays in reach, and the active tab is always in sight.
check = Checks()
d = fixture("fixture-many-tabs")
for i in range(40):
    os.makedirs(os.path.join(d, "folder %02d" % i))
x = Fex(d, port=47857)


def hits():
    return [(h["id"], h["rect"]) for h in x.cmd("hits")]


def at(px, py):
    """What a click there would touch: the last one laid there."""
    return next((i for i, r in reversed(hits()) if r[0] <= px < r[0] + r[2] and r[1] <= py < r[1] + r[3]), None)


def middle(id):
    r = next(r for i, r in hits() if i == id)
    return r[0] + r[2] / 2, r[1] + r[3] / 2


def fine(label):
    """The buttons of the window answer, and so do "+" and the active tab."""
    time.sleep(0.4)
    bad = [(i, at(*middle(i))) for i in ("Min", "Max", "Close") if at(*middle(i)) != i]
    w = x.state()["lay"]["w"]
    lay = dict(hits())
    plus, here = lay.get("NewTab"), lay.get("Tab(%d)" % x.state()["cur"])
    check(label + ": the buttons of the window are free", not bad, bad)
    check(label + ": + is in reach", plus and plus[0] + plus[2] <= dict(hits())["Min"][0] and at(plus[0] + plus[2] / 2, plus[1] + plus[3] / 2) == "NewTab", plus)
    check(label + ": the active tab is in sight", here and here[2] >= 30 and here[0] >= 0 and here[0] + here[2] <= plus[0], (here, plus, w))


try:
    x.wait()
    x.cmd("size", w=1100, h=700)
    for i in range(11):
        x.key(L("T"), ctrl=True)
        x.nav(os.path.join(d, "folder %02d" % i))
    fine("12 tabs")
    x.shot("many-tabs-12")
    for i in range(11, 19):
        x.key(L("T"), ctrl=True)
        x.nav(os.path.join(d, "folder %02d" % i))
    fine("20 tabs")
    x.shot("many-tabs-20")
    for i in range(19, 34):
        x.key(L("T"), ctrl=True)
        x.nav(os.path.join(d, "folder %02d" % i))
    fine("35 tabs")
    x.shot("many-tabs-35")

    # the keyboard goes to a tab that is out of sight: the row follows
    x.key(L("1"), ctrl=True)
    check("Ctrl+1 goes to the first tab", x.state()["cur"] == 0, x.state()["cur"])
    fine("the first of 35 tabs")
    x.shot("many-tabs-35-first")

    # the wheel over the tabs moves the row and nothing else
    before, s0 = dict(hits())["Tab(5)"], x.state()
    px, py = before[0] + before[2] / 2, before[1] + before[3] / 2
    x.mouse("wheel", x=px, y=py, dy=-3)
    time.sleep(0.5)
    s1 = x.state()
    check("the wheel over the tabs scrolls the row", at(px, py) not in ("Tab(5)", None) and s1["cur"] == s0["cur"], at(px, py))
    check("and not the list under it", s1["target"] == s0["target"], s1["target"])
    seen = at(px, py)
    x.click(seen)
    check("a click there opens the tab that shows there", "Tab(%d)" % x.state()["cur"] == seen, (seen, x.state()["cur"]))

    # dragged along the row, a tab goes where it is dropped, even when the row has scrolled
    here = dict(hits())["Tab(%d)" % x.state()["cur"]]
    cur, y = x.state()["cur"], here[1] + here[3] / 2
    moved = x.state()["loc"]
    x.mouse("down", x=here[0] + 10, y=y)
    x.mouse("move", x=here[0] + 16, y=y)
    x.mouse("move", x=here[0] + 10 + 2 * (here[2] + 4), y=y)
    x.mouse("up", x=here[0] + 10 + 2 * (here[2] + 4), y=y)
    s = x.state()
    check("a tab dragged two places goes two places", s["cur"] == cur + 2 and s["tabs"][cur + 2]["loc"] == moved, (cur, s["cur"]))

    # closing them: the row comes back to its first place
    while len(x.state()["tabs"]) > 3:
        x.key(L("W"), ctrl=True)
    fine("3 tabs")
    r = dict(hits())["Tab(0)"]
    check("a few tabs: full width, from the left edge", r[0] < 20 and r[2] > 150, r)

    # the smallest window
    for i in range(12):
        x.key(L("T"), ctrl=True)
        x.nav(os.path.join(d, "folder %02d" % i))
    x.cmd("size", w=480, h=420)
    fine("15 tabs in a small window")
    x.shot("many-tabs-small")
finally:
    x.close()
check.done()
