import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from fex import *

# Tabs change places: dragged with the mouse (the others make room as it goes), or with Ctrl+Shift+Page Up and
# Ctrl+Shift+Page Down. A simple click on a tab never moves it.
check = Checks()
d = fixture("fixture-tabs")
x = Fex(d, port=47851)
PGUP, PGDN = 0x21, 0x22


def order():
    s = x.state()
    return [os.path.basename(t["loc"]) for t in s["tabs"]], s["cur"]


def tab_rect(i):
    for h in x.cmd("hits"):
        if h["id"] == "Tab(%d)" % i:
            return h["rect"]
    raise RuntimeError("no Tab(%d)" % i)


try:
    x.wait()
    for name in ["Alpha", "beta", "Gamma"]:
        x.key(L("T"), ctrl=True)
        x.nav(os.path.join(d, name))
    names, cur = order()
    check("four tabs, the last one active", names == ["fixture-tabs", "Alpha", "beta", "Gamma"] and cur == 3, (names, cur))

    # a click on a tab activates it, nothing moves
    x.click("Tab(1)")
    names, cur = order()
    check("a click activates a tab and moves nothing", names == ["fixture-tabs", "Alpha", "beta", "Gamma"] and cur == 1, (names, cur))

    # drag the first tab onto the third one
    r0, r2 = tab_rect(0), tab_rect(2)
    y = r0[1] + r0[3] / 2
    x.mouse("down", x=r0[0] + 20, y=y)
    x.mouse("move", x=r0[0] + 26, y=y)
    s = x.state()
    check("pulling a tab starts moving it", s["drag"] == "TabMove", s["drag"])
    x.mouse("move", x=r2[0] + r2[2] / 2 + 20, y=y)
    names, cur = order()
    check("the other tabs make room while it moves", names == ["Alpha", "beta", "fixture-tabs", "Gamma"] and cur == 2, (names, cur))
    x.shot("tabs-dragging")
    x.mouse("up", x=r2[0] + r2[2] / 2 + 20, y=y)
    s = x.state()
    names, cur = order()
    check("dropped there, it stays there, active", names == ["Alpha", "beta", "fixture-tabs", "Gamma"] and cur == 2 and s["drag"] == "None", (names, cur, s["drag"]))
    check("the moved tab still shows its folder", s["loc"] == d and s["rows"] > 0, s["loc"])

    # past the ends: first or last place, and back
    r3 = tab_rect(3)
    x.mouse("down", x=tab_rect(2)[0] + 20, y=y)
    x.mouse("move", x=tab_rect(2)[0] + 30, y=y)
    x.mouse("move", x=r3[0] + r3[2] + 400, y=y)
    x.mouse("up", x=r3[0] + r3[2] + 400, y=y)
    names, cur = order()
    check("dragged past the last tab, it becomes the last", names == ["Alpha", "beta", "Gamma", "fixture-tabs"] and cur == 3, (names, cur))
    x.mouse("down", x=tab_rect(3)[0] + 20, y=y)
    x.mouse("move", x=tab_rect(3)[0] + 10, y=y)
    x.mouse("move", x=0, y=y)
    x.mouse("up", x=0, y=y)
    names, cur = order()
    check("dragged before the first tab, it becomes the first", names == ["fixture-tabs", "Alpha", "beta", "Gamma"] and cur == 0, (names, cur))

    # the keyboard: Ctrl+Shift+Page Down / Page Up move the active tab one place
    x.key(PGDN, ctrl=True, shift=True)
    names, cur = order()
    check("Ctrl+Shift+Page Down moves the tab right", names == ["Alpha", "fixture-tabs", "beta", "Gamma"] and cur == 1, (names, cur))
    x.key(PGDN, ctrl=True, shift=True)
    x.key(PGDN, ctrl=True, shift=True)
    x.key(PGDN, ctrl=True, shift=True)
    names, cur = order()
    check("at the end it stays at the end", names == ["Alpha", "beta", "Gamma", "fixture-tabs"] and cur == 3, (names, cur))
    x.click("Row(1)")
    before = x.state()["sel"]
    x.key(PGUP, ctrl=True, shift=True)
    names, cur = order()
    check("Ctrl+Shift+Page Up moves it left", names == ["Alpha", "beta", "fixture-tabs", "Gamma"] and cur == 2, (names, cur))
    s = x.state()
    check("moving the tab does not touch the selection in its list", s["loc"] == d and s["sel"] == before and len(before) == 1, (s["sel"], before))

    # the rest of the tab bar still follows the new order
    x.key(L("W"), ctrl=True)
    names, cur = order()
    check("Ctrl+W closes the moved tab, not another", names == ["Alpha", "beta", "Gamma"], (names, cur))
    x.key(L("1"), ctrl=True)
    check("Ctrl+1 goes to the first tab of the new order", order()[1] == 0 and x.state()["loc"].endswith("Alpha"), x.state()["loc"])
    x.shot("tabs-moved")
finally:
    x.close()
check.done()
