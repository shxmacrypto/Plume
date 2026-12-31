import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from fex import *

# F2 on several files: the new names are shown first, a name already taken stops the button, nothing is overwritten,
# the files stay selected under their new names, Ctrl+Z (and the button of the message) brings the old ones back.

d = fixture("fixture-rename-many")
for n in ("IMG_1.jpg", "img_2.jpg", "IMG_3.JPG", "Trip 2.jpg"):
    with open(os.path.join(d, n), "w") as f:
        f.write(n)
x = Fex(d, port=47829)
check = Checks()
read = lambda n: open(os.path.join(d, n)).read()


def wait_for(names, what):
    end = time.time() + 10
    while time.time() < end:
        if all(os.path.exists(os.path.join(d, n)) for n in names) and not x.state()["busy"]:
            return True
        time.sleep(0.05)
    return False


def pick(names):
    have = x.names()
    for i, n in enumerate(names):
        x.click("Row(%d)" % have.index(n), ctrl=i > 0)


try:
    x.wait()
    pick(["IMG_1.jpg", "img_2.jpg", "IMG_3.JPG"])
    x.key(VK["F2"])
    s = x.state()
    check("the box is open", s["sheet"] and s["sheet"]["kind"].startswith("names:Number"), s["sheet"])
    x.edit("Trip")
    s = x.state()["sheet"]
    check("the names to come are shown, extensions kept", s["names"] == ["Trip 1.jpg", "Trip 2.jpg", "Trip 3.JPG"], s)
    check("a name already taken is counted", s["kind"].endswith(":1"), s["kind"])
    x.editkey(VK["ENTER"])
    check("Enter does nothing while a name is taken", x.state()["sheet"] is not None and read("IMG_1.jpg") == "IMG_1.jpg")
    x.click("BatchWay(1)")
    check("the other way opens on what to look for", x.state()["edit"] == "Names(1)", x.state()["edit"])
    x.edit("img_")
    x.click("SheetField(2)")
    x.edit("Iceland ")
    s = x.state()["sheet"]
    check("the text is replaced whatever the case", s["names"] == ["Iceland 1.jpg", "Iceland 2.jpg", "Iceland 3.JPG"], s)
    x.click("SheetOk")
    check("the files have their new names", wait_for(s["names"], "renamed") and read("Iceland 2.jpg") == "img_2.jpg")
    s = x.wait(lambda s: len(s["sel"]) == 3 and s["load"] == "ready", what="selection back")
    check("they stay selected", sorted(s["sel"]) == ["Iceland 1.jpg", "Iceland 2.jpg", "Iceland 3.JPG"], s["sel"])
    check("the message offers Undo", s["toast_undo"] and s["toast"], s["toast"])
    x.click("ToastUndo")
    check("Undo brings the old names back", wait_for(["IMG_1.jpg", "img_2.jpg", "IMG_3.JPG"], "undone") and not os.path.exists(os.path.join(d, "Iceland 1.jpg")))
    check("the other file was never touched", read("Trip 2.jpg") == "Trip 2.jpg")
    # one file: its name is edited in its place, as always
    x.wait(lambda s: "IMG_1.jpg" in s["visible"], what="old names listed")
    pick(["IMG_1.jpg"])
    x.key(VK["F2"])
    s = x.state()
    check("one file: no box", s["sheet"] is None and s["edit"].startswith("Rename"), s["edit"])
    x.editkey(VK["ESC"])
    # the message is about the last thing done: something else done while it shows takes its button away
    pick(["IMG_1.jpg", "img_2.jpg"])
    x.key(VK["F2"])
    x.wait(lambda s: s["sheet"], what="the box")
    time.sleep(0.3)
    x.click("BatchWay(0)")
    x.edit("Two")
    x.click("SheetOk")
    x.wait(lambda s: s["toast_undo"], what="the message of the two files")
    x.wait(lambda s: "Two 1.jpg" in s["visible"], what="the two names")
    n = x.state()["undo"]
    pick(["a1.txt"])
    x.key(VK["F2"])
    x.edit("one")
    x.editkey(VK["ENTER"])
    s = x.wait(lambda s: s["undo"] == n + 1, what="the other rename")
    check("the button of the message can not undo something else", not s["toast_undo"], s["toast"])
finally:
    x.close()
check.done()
