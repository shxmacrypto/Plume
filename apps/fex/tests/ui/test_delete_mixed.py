import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from fex import *

# Delete a selection of search results taken from two folders that hold the same names: exactly the selected files go
# to the Recycle Bin (never their namesakes), Ctrl+Z brings them back, and the right-click menu offers Delete for it.

d = fixture("fixture-delete-mixed")
for folder in ("P", "Q"):
    os.makedirs(os.path.join(d, folder))
    for name in ("zz-one.txt", "zz-two.txt"):
        with open(os.path.join(d, folder, name), "wb") as f:
            f.write(folder.encode() * 100)
x = Fex(d, port=47827, index=d)


def clean_recycle_bin(d):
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
                if os.path.exists(data):
                    os.remove(data)
                os.remove(os.path.join(bin_, n))
check = Checks()


def row(folder, name):
    s = x.state()
    for i, (n, f) in enumerate(zip(s["visible"], s["folders"])):
        if n == name and f == os.path.join(d, folder):
            return i
    raise RuntimeError("no row %s\\%s in %s" % (folder, name, s["visible"]))


def search(text):
    if x.state()["edit"] != "Search":
        x.click("Search")
    x.edit(text)
    return x.wait(lambda s: s["load"] == "ready" and not s["stale"] and s["loc"] == "search:" + text, what="results")


def select_both():
    x.click("Row(%d)" % row("P", "zz-one.txt"))
    x.click("Row(%d)" % row("Q", "zz-two.txt"), ctrl=True)
    return x.wait(lambda s: s["sel_count"] == 2, what="two selected")


gone = [os.path.join(d, "P", "zz-one.txt"), os.path.join(d, "Q", "zz-two.txt")]
kept = [os.path.join(d, "P", "zz-two.txt"), os.path.join(d, "Q", "zz-one.txt")]
try:
    x.wait()
    x.wait(lambda s: s["index_ready"], timeout=15, what="index ready")
    s = search("zz")
    check("four results from two folders", sorted(s["visible"]) == ["zz-one.txt", "zz-one.txt", "zz-two.txt", "zz-two.txt"], s["visible"])
    select_both()
    x.key(VK["DELETE"])
    end = time.time() + 10
    while any(os.path.exists(p) for p in gone) and time.time() < end:
        time.sleep(0.2)
    check("the two selected files are gone", not any(os.path.exists(p) for p in gone))
    check("their namesakes in the other folder are untouched", all(os.path.exists(p) for p in kept))
    x.key(L("Z"), ctrl=True)
    end = time.time() + 10
    while not all(os.path.exists(p) for p in gone) and time.time() < end:
        time.sleep(0.2)
    check("Ctrl+Z brings both back, contents intact",
          all(os.path.exists(p) for p in gone) and open(gone[0], "rb").read() == b"P" * 100 and open(gone[1], "rb").read() == b"Q" * 100)
    # the right-click menu of such a selection: our entries, with Delete
    x.wait(lambda s: len(s["visible"]) == 4, timeout=10, what="results again")
    select_both()
    x.cmd("menu", choose=None)
    x.mouse("click", "Row(%d)" % row("Q", "zz-two.txt"), button="right")
    labels = x.cmd("menu_last")
    check("the menu of a two-folder selection offers Delete", any(l.lower() in ("delete", "supprimer") for l in labels), labels)
finally:
    x.close()
    clean_recycle_bin(d)
check.done()
