import os, shutil, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from fex import *

# A drive without a journal (USB stick, card, network) is read in full every 15 minutes only. What Plume FEx itself does
# there, and what is no longer there, shows in the results at once. A folder plays the drive.
d = fixture("fixture-follow-main")
usb = os.path.join(OUT, "fixture-follow-usb")
shutil.rmtree(usb, ignore_errors=True)
os.makedirs(os.path.join(usb, "Trip"))
for n in ("dune-1.jpg", "dune-2.jpg", "dune-3.jpg"):
    with open(os.path.join(usb, "Trip", n), "wb") as f:
        f.write(b"x" * 100)
x = Fex(d, port=47858, index=d, env={"PLUME_FEX_EXTRA_ROOTS": usb})
check = Checks()


def settled(names, what):
    try:
        x.wait(lambda s: sorted(s["visible"]) == names, timeout=5, what=what)
    except Exception:
        pass
    return x.state()["visible"]


try:
    x.wait()
    x.wait(lambda s: s["index_ready"], timeout=15, what="index ready")
    x.click("Search")
    x.edit("dune")
    s = x.wait(lambda s: s["load"] == "ready" and not s["stale"] and s["filter"] == "dune", what="results")
    if not s["everywhere"]:
        x.click("ScopeAll")
    x.wait(lambda s: s["rows"] == 3, what="three files")

    # renamed here: the new name takes the place of the old one
    x.click("Row(%d)" % x.names().index("dune-1.jpg"))
    x.key(VK["F2"])
    x.edit("dune-one.jpg")
    x.editkey(VK["ENTER"])
    seen = settled(["dune-2.jpg", "dune-3.jpg", "dune-one.jpg"], "the new name")
    check("a file renamed in the results of a stick shows its new name", sorted(seen) == ["dune-2.jpg", "dune-3.jpg", "dune-one.jpg"], seen)

    # deleted by another program: gone at the next look, and it does not come back with the next search
    os.remove(os.path.join(usb, "Trip", "dune-2.jpg"))
    x.key(VK["F5"])
    seen = settled(["dune-3.jpg", "dune-one.jpg"], "two files")
    check("a file that is gone leaves the results", sorted(seen) == ["dune-3.jpg", "dune-one.jpg"], seen)
    time.sleep(1)
    x.key(VK["F5"])
    x.wait(lambda s: s["load"] == "ready" and not s["stale"], what="again")
    check("and stays away", x.state()["total"] == 2, x.state()["visible"])

    # its folder too
    shutil.rmtree(os.path.join(usb, "Trip"))
    x.key(VK["F5"])
    check("a folder that is gone takes its files with it", settled([], "nothing") == [], x.state()["visible"])
finally:
    x.close()
check.done()
