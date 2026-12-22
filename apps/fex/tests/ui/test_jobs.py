# Long work: its progress, Cancel, the question on names already taken, closing the window meanwhile, and "Previous
# versions" (Plume Backup beside Plume FEx, with an invented plan in a temporary folder).
import os, socket, sys, tarfile, zipfile
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from fex import *

d = fixture("fixture-jobs")
big = os.path.join(d, "big.bin")
with open(big, "wb") as f:
    for _ in range(12):
        f.write(os.urandom(32 << 20))
with zipfile.ZipFile(os.path.join(d, "Trip.zip"), "w") as z:
    z.writestr("notes.md", "from the archive")
    z.writestr("Alpha/inside.txt", "from the archive")
    z.writestr("new.txt", "new")
slow = os.path.join(d, "slow.tar.bz2")
with tarfile.open(slow, "w:bz2", compresslevel=9) as t:
    part = os.path.join(d, "part.bin")
    with open(part, "wb") as f:
        f.write(os.urandom(48 << 20))
    t.add(part, "part.bin")
    os.remove(part)
back = os.path.join(OUT, "jobs-backup")
shutil.rmtree(back, ignore_errors=True)
os.makedirs(os.path.join(back, "Drive"))
bport = 47898 + PORT_SHIFT
extra = {"PLUME_BACKUP_DIR": back, "PLUME_BACKUP_NOACTIVATE": "1", "PLUME_BACKUP_TEST_PORT": str(bport),
         "PLUME_BACKUP_RUN_KEY": r"Software\PlumeSuiteTest\Run", "PLUME_SUITE_LANG": "en"}
x = Fex(d, port=47896, env=extra)
check = Checks()


def rclick(name, choose=None):
    row = x.names().index(name)
    x.cmd("menu", choose=choose)
    x.mouse("click", "Row(%d)" % row, button="right")
    return x.cmd("menu_last")


def odd():
    return [n for n in os.listdir(d) if n.endswith(".part") or n.startswith(".plume-extract")]


def read(*rel):
    with open(os.path.join(d, *rel)) as f:
        return f.read()


try:
    x.wait()
    before = sorted(os.listdir(d))
    # a compression, stopped half way
    rclick("big.bin", "Compress to ZIP file")
    s = x.wait(lambda s: s["transfer"] and s["transfer"]["done"] > 0, what="progress")
    check("the progress is known", 0 < s["transfer"]["done"] <= s["transfer"]["total"] == os.path.getsize(big), s["transfer"])
    check("the PC is kept awake", s["awake"] == 1, s["awake"])
    x.shot("job-progress")
    x.click("StopWork")
    s = x.wait(lambda s: s["busy"] is None, what="stopped")
    check("Cancel leaves nothing", sorted(os.listdir(d)) == before and s["toast"] == "Stopped.", (sorted(os.listdir(d)), s["toast"]))
    check("the PC may sleep again", s["awake"] == 0, s["awake"])
    # an extraction by Windows' tar.exe, stopped too
    rclick("slow.tar.bz2", "Extract to “slow\\”")
    x.wait(lambda s: s["transfer"] and s["transfer"]["done"] > 0, what="progress of the extraction")
    x.click("StopWork")
    x.wait(lambda s: s["busy"] is None, what="extraction stopped")
    check("an extraction stopped leaves nothing", sorted(os.listdir(d)) == before, sorted(os.listdir(d)))

    # names already taken: the question, and its answers
    def here():
        rclick("Trip.zip", "Extract here")
        return x.wait(lambda s: s["sheet"], what="the question")["sheet"]

    q = here()
    check("the names taken are told", sorted(q["kind"][6:].split("|")) == ["Alpha\\inside.txt", "notes.md"], q)
    x.shot("job-taken")
    x.click("SheetCancel")
    x.wait(lambda s: s["busy"] is None and not s["sheet"], what="given up")
    check("no answer: nothing is added", sorted(os.listdir(d)) == before and read("Alpha", "inside.txt") == "hello")
    here()
    x.click("SheetSkip")
    x.wait(lambda s: s["busy"] is None and "new.txt" in s["visible"], what="skipped")
    check("Skip keeps the files there", read("Alpha", "inside.txt") == "hello" and read("new.txt") == "new")
    os.remove(os.path.join(d, "new.txt"))
    here()
    x.click("SheetOk")
    x.wait(lambda s: s["busy"] is None and "notes (2).md" in s["visible"], what="both kept")
    check("Keep both", read("Alpha", "inside.txt") == "hello" and read("Alpha", "inside (2).txt") == "from the archive" == read("notes (2).md"))

    # closing the window meanwhile
    rclick("big.bin", "Compress to ZIP file")
    x.wait(lambda s: s["transfer"] and s["transfer"]["done"] > 0, what="progress")
    x.cmd("close")
    s = x.wait(lambda s: s["sheet"], what="the question before closing")
    check("closing during a job asks first", s["sheet"]["kind"].startswith("closing:"), s["sheet"])
    x.shot("job-closing")
    x.click("SheetCancel")
    s = x.state()
    check("Cancel: the window stays and the job goes on", s["busy"] is not None and not s["sheet"], (s["busy"], s["sheet"]))
    x.click("StopWork")
    x.wait(lambda s: s["busy"] is None, what="stopped")

    # previous versions
    check("without a plan, no previous versions", "Previous versions" not in rclick("notes.md"))
    plan = {"id": 1, "name": "Docs", "folder": "Docs", "sources": [d], "dest": os.path.join(back, "Drive"), "schedule": "manual", "hour": 12, "mode": "versions"}
    with open(os.path.join(back, "plans.json"), "w") as f:
        json.dump({"plans": [plan], "states": {}}, f)
    if os.path.isfile(os.path.join(os.path.dirname(EXE), "plume-backup.exe")):
        rclick("notes.md", "Previous versions")
        b = None
        for _ in range(200):
            try:
                b = socket.create_connection(("127.0.0.1", bport), 20)
                break
            except OSError:
                time.sleep(0.1)
        check("Plume Backup opens", b is not None)
        if b:
            bf = b.makefile("rw", encoding="utf-8", newline="\n")

            def ask(c):
                bf.write(json.dumps({"cmd": c}) + "\n")
                bf.flush()
                return json.loads(bf.readline())

            end = time.time() + 15
            while time.time() < end and ask("state")["view"] != "Restore":
                time.sleep(0.1)
            st = ask("state")
            check("on its Restore page, for that plan", st["view"] == "Restore" and st["restore"]["plan"] == 0, (st["view"], st["restore"]["plan"]))
            ask("quit")
    else:
        print("(plume-backup.exe is not beside Plume FEx: its opening is not tested)")

    # stop and close
    rclick("big.bin", "Compress to ZIP file")
    x.wait(lambda s: s["transfer"] and s["transfer"]["done"] > 0, what="progress")
    x.cmd("close")
    x.wait(lambda s: s["sheet"], what="the question before closing")
    x.click("SheetOk")
    x.p.wait(10)
    check("Stop and close leaves nothing half made", not odd() and "big.zip" not in os.listdir(d), os.listdir(d))
finally:
    if x.p.poll() is None:
        x.p.kill()  # this TEST instance only
    shutil.rmtree(d, ignore_errors=True)
    shutil.rmtree(back, ignore_errors=True)
check.done()
sys.exit(0 if check.ok else 1)
