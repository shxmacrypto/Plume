import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from fex import *

# Renaming one item: the field stays on its item when the window or the view changes, a click on another file selects that
# file, Tab goes on to the next one, a very long "extension" is treated the same way by the list and by the field.
check = Checks()
d = fixture("fixture-rename")
LONG = "report.final-version"
with open(os.path.join(d, LONG), "w") as f:
    f.write("x")
x = Fex(d, port=47856)
F2 = VK["F2"]


def row(name):
    return x.names().index(name)


def edit_rect():
    """Where the field of Windows is, in the window's own units, and where its item is."""
    return x.state()["edit_rect"]


def row_rect(name):
    s = x.state()
    if s["thumbs"]:
        r = x.cmd("tile", row=row(name))
        return r[0], r[1], r[2], r[3]
    l = s["lay"]["list"]
    y = l[1] + 4 + row(name) * s["row_h"] - s["scroll"]
    return l[0], y, l[2], s["row_h"]


def on_item(name):
    (ex, ey, ew, eh), (rx, ry, rw, rh) = edit_rect(), row_rect(name)
    return rx <= ex and ex + ew <= rx + rw and ry <= ey + 1 and ey + eh <= ry + rh + 1, ((ex, ey, ew, eh), (rx, ry, rw, rh))


try:
    x.wait()
    # the field follows its item
    x.click("Row(%d)" % row("a2.txt"))
    x.key(F2)
    check("F2 opens the field on the item", x.state()["edit"].startswith("Rename") and on_item("a2.txt")[0], on_item("a2.txt"))
    x.cmd("size", w=760, h=520)
    time.sleep(0.3)
    check("the window gets smaller: the field keeps to its item", x.state()["edit"] is None or on_item("a2.txt")[0], on_item("a2.txt"))
    x.cmd("size", w=1100, h=700)
    time.sleep(0.3)
    check("bigger again: the field keeps to its item", x.state()["edit"] is None or on_item("a2.txt")[0], on_item("a2.txt"))
    s = x.state()
    if s["edit"] is None:
        x.key(F2)
    l = x.state()["lay"]["list"]
    x.mouse("wheel", x=l[0] + l[2] / 2, y=l[1] + 100, dy=1, ctrl=True)
    time.sleep(0.3)
    s = x.state()
    check("Ctrl+wheel to icons: no field is left over another item", s["thumbs"] and (s["edit"] is None or on_item("a2.txt")[0]), (s["edit"], s["thumbs"], on_item("a2.txt")))
    x.editkey(VK["ESC"]) if s["edit"] else None
    # the menu key opens the menu on the item, wherever the icons put it
    x.cmd("menu")
    x.key(0x5D)
    time.sleep(0.5)
    (mx, my), (tx, ty, tw, th) = x.cmd("menu_at"), row_rect("a2.txt")
    check("the menu key among icons: the menu opens on the item", x.cmd("menu_last") and tx <= mx <= tx + tw and ty <= my <= ty + th, ((mx, my), (tx, ty, tw, th)))
    x.key(L("6"), ctrl=True, shift=True)
    x.wait(lambda s: not s["thumbs"], what="details")

    # a click on another file gives the new name, and selects the file that was clicked
    x.click("Row(%d)" % row("a2.txt"))
    x.key(F2)
    x.edit("renamed")
    x.click("Row(%d)" % row("notes.md"))
    s = x.wait(lambda s: "renamed.txt" in s["visible"] or "renamed" in s["visible"], what="the new name")
    new = "renamed.txt" if "renamed.txt" in s["visible"] else "renamed"
    time.sleep(0.6)
    s = x.state()
    check("the file clicked while renaming another one is selected", s["sel"] == ["notes.md"] and s["focus_name"] == "notes.md", (s["sel"], s["focus_name"]))

    # Enter keeps the renamed file selected, wherever it goes in the list
    x.click("Row(%d)" % row(new))
    x.key(F2)
    x.edit("zz.txt")
    x.editkey(VK["ENTER"])
    x.wait(lambda s: "zz.txt" in s["visible"], what="zz.txt")
    s = x.wait(lambda s: s["sel"] == ["zz.txt"], timeout=3, what="zz.txt selected")
    check("Enter: the renamed file stays selected", s["focus_name"] == "zz.txt", s["focus_name"])

    # extensions hidden: what follows a dot is an extension for the field exactly when the list hides it
    x.cmd("menu")
    x.click("More")
    if "Show file name extensions [x]" in x.cmd("menu_last"):
        x.cmd("menu", choose="Show file name extensions")
        x.click("More")
        time.sleep(0.5)
    x.click("Row(%d)" % row("zz.txt"))
    x.key(F2)
    check("extensions hidden: the field has the name without it", x.state()["edit_text"] == "zz", x.state()["edit_text"])
    x.editkey(VK["ESC"])
    x.click("Row(%d)" % row(LONG))
    x.key(F2)
    check("a long end after a dot shows in the list, and in the field", x.state()["edit_text"] == LONG, x.state()["edit_text"])
    x.editkey(VK["ESC"])
finally:
    x.close()
check.done()
