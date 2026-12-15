import os, sys, shutil, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fex
from fex import *

# Undo (Ctrl+Z) after "Delete" picked in the right-click menu (the Explorer's own entry), not only after the Delete
# key. The file goes to the real Recycle Bin and comes back; at the end, anything this test left there is removed.

d = fixture("fixture-undo-menu")
x = Fex(d, port=47826)
check = Checks()


def clean_recycle_bin():
    """Remove from the Recycle Bin what this test sent there (and only that)."""
    root = os.path.join(os.path.splitdrive(d)[0] + "\\", "$Recycle.Bin")
    for sid in os.listdir(root) if os.path.isdir(root) else []:
        bin_ = os.path.join(root, sid)
        try:
            names = os.listdir(bin_)
        except OSError:
            continue
        for n in names:
            if not n.startswith("$I"):
                continue
            raw = open(os.path.join(bin_, n), "rb").read()
            if len(raw) < 28:
                continue
            length = int.from_bytes(raw[24:28], "little")
            orig = raw[28:28 + length * 2].decode("utf-16-le", "replace").rstrip("\x00")
            if orig.lower().startswith(d.lower()):
                data = os.path.join(bin_, "$R" + n[2:])
                if os.path.isdir(data):
                    shutil.rmtree(data, ignore_errors=True)
                elif os.path.exists(data):
                    os.remove(data)
                os.remove(os.path.join(bin_, n))


def rclick(name, choose=None):
    row = x.names().index(name)
    x.cmd("menu", choose=choose)
    x.mouse("click", "Row(%d)" % row, button="right")
    return x.cmd("menu_last")


try:
    x.wait()
    x.click("Row(%d)" % x.names().index("a2.txt"))
    labels = rclick("a2.txt")
    delete = next((l for l in labels if l.replace("&", "").strip().lower() in ("delete", "supprimer")), None)
    check("the right-click menu has the Explorer's Delete", delete is not None, labels)
    rclick("a2.txt", choose=delete)
    x.wait(lambda s: "a2.txt" not in s["visible"], timeout=10, what="deleted")
    check("Delete from the menu sends the file away", not os.path.exists(os.path.join(d, "a2.txt")))
    x.key(L("Z"), ctrl=True)
    s = x.wait(lambda s: s["toast"] in ("Undone.", "Nothing to undo.") or (s["toast"] or "").startswith("That could not"), what="undo")
    check("Ctrl+Z after Delete from the menu is not 'Nothing to undo'", s["toast"] == "Undone.", s["toast"])
    a2 = os.path.join(d, "a2.txt")
    end = time.time() + 10
    while not os.path.exists(a2) and time.time() < end:
        time.sleep(0.2)
    check("the file comes back from the Recycle Bin, contents intact", os.path.exists(a2) and open(a2, "rb").read() == b"x" * 2000)
    # the same from a mini panel (Ctrl+right-click a folder)
    x.cmd("menu", choose=None)
    x.mouse("click", "Row(%d)" % x.names().index("Alpha"), button="right", ctrl=True)
    s = x.wait(lambda s: s["panels"] and s["panels"][0]["ready"], what="mini panel")
    pid = s["panels"][0]["id"]
    row = s["panels"][0]["rows"].index("inside.txt")
    x.cmd("menu", choose=delete)
    x.mouse("click", "PanelRow(%d, %d)" % (pid, row), button="right")
    inside = os.path.join(d, "Alpha", "inside.txt")
    x.wait(lambda s: "inside.txt" not in s["panels"][0]["rows"], timeout=10, what="deleted in panel")
    check("Delete from a mini panel's menu sends the file away", not os.path.exists(inside))
    x.key(L("Z"), ctrl=True)
    # the toast of the first undo may still show: judge by the file itself
    end = time.time() + 10
    while not os.path.exists(inside) and time.time() < end:
        time.sleep(0.2)
    s = x.state()
    check("Ctrl+Z after Delete from a mini panel brings the file back, contents intact",
          os.path.exists(inside) and open(inside, "rb").read() == b"hello", s["toast"])
finally:
    x.close()
    clean_recycle_bin()
check.done()
