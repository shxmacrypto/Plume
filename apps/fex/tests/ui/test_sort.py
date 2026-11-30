import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from fex import *

# Newest first, in a profile that never chose: folders before files, each newest first; a sort the person picks is kept.
d = fixture("fixture-sort")
now = time.time()
for n, age in [("a1.txt", 500), ("a2.txt", 100), ("a10.txt", 900), ("notes.md", 50), ("photo.png", 300), ("Zed.bin", 700), ("data.json", 200),
               ("Alpha", 400), ("beta", 60), ("Gamma", 800)]:
    os.utime(os.path.join(d, n), (now - age, now - age))
check = Checks()
WANT = ["beta", "Alpha", "Gamma", "notes.md", "a2.txt", "data.json", "photo.png", "a1.txt", "Zed.bin", "a10.txt"]
x = Fex(d, port=47840, profile="prof-sort", by_name=False)
try:
    s = x.wait(lambda s: not s["stale"], what="folder read")
    check("newest first by default, folders before files", s["sort"] == "Modified" and not s["asc"] and [n for n in s["visible"] if n != ".secret"][:10] == WANT, s["visible"])
    x.nav(os.path.join(d, "Alpha"))
    s = x.wait(lambda s: not s["stale"] and s["loc"].endswith("Alpha"), what="Alpha")
    check("same sort in the next folder", s["sort"] == "Modified" and not s["asc"], (s["sort"], s["asc"]))
    x.nav(d)
    x.wait(lambda s: not s["stale"] and s["loc"] == d, what="back")
    open(os.path.join(d, "fresh.txt"), "w").close()
    s = x.wait(lambda s: "fresh.txt" in s["visible"], timeout=10, what="new file seen")
    check("a new file comes first among the files", s["visible"][3] == "fresh.txt", s["visible"])
    x.click("Header(Name)")
    s = x.state()
    check("by name when asked", s["sort"] == "Name" and s["asc"] and s["visible"][:3] == ["Alpha", "beta", "Gamma"], s["visible"])
finally:
    x.close()
y = Fex(d, port=47841, profile="prof-sort", fresh=False)
try:
    s = y.wait(lambda s: not s["stale"], what="second start")
    check("the chosen sort is kept after a restart", s["sort"] == "Name" and s["asc"], (s["sort"], s["asc"]))
finally:
    y.close()
check.done()
