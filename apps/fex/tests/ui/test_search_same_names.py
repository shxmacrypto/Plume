import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from fex import *

# Search results that hold the same file name in two folders: F2 renames the one selected, the selection stays on the
# very same files when the results are computed again, and nothing offers to compress files of several folders.

d = fixture("fixture-same-names")
for folder in ("P", "Q", "R"):
    os.makedirs(os.path.join(d, folder))
    with open(os.path.join(d, folder, "zz-notes.txt"), "w") as f:
        f.write(folder)
with open(os.path.join(d, "Q", "zz-other.txt"), "w") as f:
    f.write("other")
x = Fex(d, port=47831, index=d, env={"PLUME_SUITE_LANG": "en"})
check = Checks()


def rows():
    s = x.state()
    return [(os.path.basename(f), n) for n, f in zip(s["visible"], s["folders"])]


def row(folder, name):
    return "Row(%d)" % rows().index((folder, name))


def results(n):
    return x.wait(lambda s: s["load"] == "ready" and not s["stale"] and len(s["visible"]) == n and s["loc"].startswith("search:"), timeout=20, what="%d results" % n)


def names(folder):
    return sorted(os.listdir(os.path.join(d, folder)))


def labels(folder, name):
    x.cmd("menu", choose=None)
    x.click(row(folder, name), button="right")
    return x.cmd("menu_last")


try:
    x.wait()
    x.wait(lambda s: s["index_ready"], timeout=20, what="index ready")
    x.click("Search"); x.edit("zz")
    results(4)
    # the menu of a selection
    x.click(row("Q", "zz-notes.txt")); x.click(row("P", "zz-notes.txt"), ctrl=True)
    check("two folders: no entry to compress", not any("ompress" in l for l in labels("P", "zz-notes.txt")), x.cmd("menu_last"))
    x.click(row("Q", "zz-notes.txt")); x.click(row("Q", "zz-other.txt"), ctrl=True)
    check("one folder: the entries are there", sum("ompress" in l for l in labels("Q", "zz-other.txt")) >= 2, x.cmd("menu_last"))
    # each of the three namesakes in turn, whatever its place in the results
    for folder in ("Q", "R", "P"):
        x.click(row(folder, "zz-notes.txt"))
        x.key(VK["F2"])
        x.wait(lambda s: s["edit"] and s["edit"].startswith("Rename"), what="rename field")
        x.edit("zz-%s.txt" % folder); x.editkey(VK["ENTER"])
        end = time.time() + 10
        while "zz-%s.txt" % folder not in names(folder) and time.time() < end:
            time.sleep(0.05)
        check("F2 renames the file selected (%s)" % folder, "zz-%s.txt" % folder in names(folder) and "zz-notes.txt" not in names(folder), [names(f) for f in "PQR"])
        x.wait(lambda s: (folder, "zz-%s.txt" % folder) in rows(), timeout=20, what="the new name in the results")
    # the results are computed again: the selection stays on the same file, not on its namesakes
    for folder in "PQR":
        with open(os.path.join(d, folder, "zz-same.txt"), "w") as f:
            f.write(folder)
    results(7)
    x.click(row("Q", "zz-same.txt"))
    s = x.state()
    check("one file selected", s["sel_count"] == 1, s["sel_count"])
    with open(os.path.join(d, "P", "zz-new.txt"), "w") as f:
        f.write("new")
    s = results(8)
    check("still one file selected after the results changed", s["sel_count"] == 1 and s["sel"] == ["zz-same.txt"], (s["sel_count"], s["sel"]))
    x.key(VK["F2"])
    x.wait(lambda s: s["edit"] and s["edit"].startswith("Rename"), what="rename field")
    x.edit("zz-mine.txt"); x.editkey(VK["ENTER"])
    time.sleep(1)
    check("and it is the same one", "zz-mine.txt" in names("Q") and "zz-same.txt" in names("P") and "zz-same.txt" in names("R"), [names(f) for f in "PQR"])
    x.key(L("Z"), ctrl=True)
    end = time.time() + 10
    while "zz-same.txt" not in names("Q") and time.time() < end:
        time.sleep(0.05)
    check("Ctrl+Z gives its name back", "zz-same.txt" in names("Q"), names("Q"))
finally:
    x.close()
check.done()
