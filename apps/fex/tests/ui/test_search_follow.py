import csv, os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from fex import *

# What the results of a search do by themselves: found by name, they follow the disk; found inside files, they are not
# read again until F5, but a file that is gone leaves them. And the filters of the button with the ways to match.

d = fixture("fixture-follow")
for name, text in [("rdv.txt", "Rendez-vous a la gare"), ("old rdv.txt", "la gare aussi")]:
    with open(os.path.join(d, "Alpha", name), "w", encoding="utf-8") as f:
        f.write(text)
os.utime(os.path.join(d, "Alpha", "old rdv.txt"), (1.5e9, 1.5e9))
table = os.path.join(OUT, "follow-export.csv")
if os.path.exists(table):
    os.remove(table)
x = Fex(d, port=47837, index=d, env={"PLUME_TEST_SAVE": table, "PLUME_SUITE_LANG": "en"})
check = Checks()
ready = lambda s: s["load"] == "ready" and not s["stale"]


def search(text):
    if x.state()["edit"] != "Search":
        x.click("Search")
    x.edit(text)
    return x.wait(lambda s: ready(s) and s["filter"] == text, what="results for " + text)


def choose(label):
    before = x.state()["generation"]
    x.cmd("menu", choose=label)
    x.click("Filter")
    return x.wait(lambda s: ready(s) and s["generation"] > before, what="results after " + label)


def write(name, text="x"):
    with open(os.path.join(d, name), "w", encoding="utf-8") as f:
        f.write(text)


try:
    x.wait()
    x.wait(lambda s: s["index_ready"], timeout=20, what="index ready")
    # ───────── by name
    search("rdv")
    x.click("Row(%d)" % x.names().index("rdv.txt"))
    write("new rdv.txt")
    s = x.wait(lambda s: ready(s) and "new rdv.txt" in s["visible"], timeout=15, what="the new file")
    check("found by name: a new file joins the results", sorted(s["visible"]) == ["new rdv.txt", "old rdv.txt", "rdv.txt"], s["visible"])
    check("the selection stays", s["sel"] == ["rdv.txt"], s["sel"])
    # ───────── inside files
    choose("Search inside files (slower)")
    s = search("gare")
    check("inside files", sorted(s["visible"]) == ["old rdv.txt", "rdv.txt"], s["visible"])
    before = s["generation"]
    write("third.txt", "encore la gare")
    for i in range(12):
        write("noise %d.txt" % i)
        time.sleep(0.5)
    s = x.state()
    check("inside files: the disk is not read again by itself", s["generation"] == before and len(s["visible"]) == 2, (before, s["generation"], s["visible"]))
    x.key(VK["F5"])
    s = x.wait(lambda s: ready(s) and s["generation"] > before and len(s["visible"]) == 3, timeout=10, what="F5")
    check("F5 reads them again", "third.txt" in s["visible"], s["visible"])
    os.remove(os.path.join(d, "third.txt"))
    x.cmd("active", on=True)
    s = x.wait(lambda s: len(s["visible"]) == 2, timeout=5, what="the file that is gone")
    check("a file that is gone leaves them", sorted(s["visible"]) == ["old rdv.txt", "rdv.txt"], s["visible"])
    # ───────── a date with the text of files, with an expression, with a quote left open
    s = choose("Date modified > This year")
    check("inside files and this year", s["visible"] == ["rdv.txt"], s["visible"])
    x.cmd("menu", choose="Export results…")
    x.click("Filter")
    end = time.time() + 10
    while time.time() < end and not (os.path.exists(table) and os.path.getsize(table) > 40):
        time.sleep(0.05)
    time.sleep(0.3)
    with open(table, encoding="utf-8-sig", newline="") as f:
        rows = list(csv.reader(f))
    check("the export has the same rows", [r[0] for r in rows[1:]] == ["rdv.txt"], rows)
    choose("Search inside files (slower)")
    s = search('"new rdv')
    check("a quote left open and this year", s["visible"] == ["new rdv.txt"], s["visible"])
    choose("Regular expression")
    s = search(r"rdv\.txt$")
    check("an expression and this year", sorted(s["visible"]) == ["new rdv.txt", "rdv.txt"], s["visible"])
finally:
    x.close()
check.done()
