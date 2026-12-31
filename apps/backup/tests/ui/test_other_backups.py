# Drives the window of Plume Backup through its test hook: the backups of another PC opened and restored, what a restore
# could not put back, files that are only in the cloud, a plan whose destination changes, a plan deleted while it runs,
# what is said of a destination that stays away and of a failure that comes back. Invented folders in a temporary
# folder: the real mouse, keyboard, settings, tray and registry are not touched.
#   cargo build --profile fast -p plume-backup --features test-hook
#   python apps/backup/tests/ui/test_other_backups.py     (BACKUP_EXE: another build, BACKUP_PORT,
#                                                          BACKUP_PICS: a folder for pictures, BACKUP_LANG, BACKUP_THEME)
import ctypes, json, os, shutil, socket, subprocess, sys, tempfile, time

HERE = os.path.dirname(os.path.abspath(__file__))
EXE = os.environ.get("BACKUP_EXE") or os.path.join(HERE, "..", "..", "..", "..", "target", "fast", "plume-backup.exe")
PORT = int(os.environ.get("BACKUP_PORT") or 47724)
PICS = os.environ.get("BACKUP_PICS")
LANG = os.environ.get("BACKUP_LANG", "en")
T = tempfile.mkdtemp(prefix="plume-backup-others-")
DOCS, DRIVE, SECOND, BACK, DATA = (os.path.join(T, x) for x in ("Documents", "Old drive", "New drive", "Back", "data"))
PLANS = os.path.join(DATA, "plans.json")
DAY = 86400
now = int(time.time())
k32 = ctypes.WinDLL("kernel32", use_last_error=True)
bad = []
n = 0


def check(what, ok, more=""):
    global n
    n += 1
    print(("PASS " if ok else "FAIL ") + what + ("" if ok else "   " + str(more)[:900]))
    if not ok:
        bad.append(what)


def put(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)


def read(path):
    try:
        return open(path, encoding="utf-8").read()
    except OSError as e:
        return str(e)


def tree(top):
    return sorted((os.path.relpath(os.path.join(d, f), top), os.path.getmtime(os.path.join(d, f))) for d, _, fs in os.walk(top) for f in fs)


def plan(i, name, dest, **k):
    return dict({"id": i, "name": name, "folder": name, "sources": [DOCS], "dest": dest, "schedule": "manual", "hour": 0, "mode": "versions"}, **k)


def ran(ago, ok=True, fail="", told=0, last_ok=None):
    t = now - ago
    return {"last_ok": t if last_ok is None else last_ok, "last_try": t, "told": told,
            "last": {"time": t, "ok": ok, "report": {"files": 3, "copied": 3}, "fail": fail}}


def plans(ps, states):
    os.makedirs(DATA, exist_ok=True)
    json.dump({"plans": ps, "states": states}, open(PLANS, "w"))


# a drive with the backups of a PC that is no more: two plans
OLD = os.path.join(DRIVE, "Plume Backup")
for v, text in (("2026-05-01 12-00-00", "first"), ("2026-05-02 12-00-00", "second")):
    top = os.path.join(OLD, "Papers", "versions", v)
    put(os.path.join(top, "Work", "report.txt"), text)
    put(os.path.join(top, "Work", "letters", "a.txt"), "a letter")
    json.dump({"plan": "Papers", "time": 1777629600 + DAY * (text == "second"), "sources": [["Work", r"C:\Users\someone\Work"]], "files": 2, "complete": True},
              open(os.path.join(top, ".plume-backup.json"), "w"))
json.dump({"machine": "another-pc", "plan": 12}, open(os.path.join(OLD, "Papers", ".plume-backup-owner.json"), "w"))
put(os.path.join(OLD, "Pictures", "current", "Pictures", "sea.jpg"), "the sea")
json.dump({"plan": "Pictures", "time": 1777629600, "sources": [["Pictures", r"C:\Users\someone\Pictures"]], "files": 1, "complete": True},
          open(os.path.join(OLD, "Pictures", "current", ".plume-backup.json"), "w"))
for i in range(3):
    put(os.path.join(DOCS, "d%d.txt" % i), "document %d" % i)
for d in (SECOND, BACK, DATA, os.path.join(T, "local"), os.path.join(T, "Empty")):
    os.makedirs(d, exist_ok=True)
env = {k: v for k, v in os.environ.items() if not k.startswith("PLUME_")}
env.update(PLUME_BACKUP_DIR=DATA, PLUME_BACKUP_NOACTIVATE="1", PLUME_BACKUP_RUN_KEY=r"Software\PlumeSuiteTest\Run", LOCALAPPDATA=os.path.join(T, "local"),
           PLUME_SUITE_LANG=LANG, PLUME_SUITE_THEME=os.environ.get("BACKUP_THEME", "dark"), PLUME_SUITE_GLASS="0", PLUME_BACKUP_TEST_PORT=str(PORT))


class App:
    def __init__(self, **more):
        self.p = subprocess.Popen([EXE], env=dict(env, **more))
        for _ in range(300):
            try:
                self.s = socket.create_connection(("127.0.0.1", PORT), 30)
                break
            except OSError:
                time.sleep(0.1)
        self.f = self.s.makefile("rw", encoding="utf-8", newline="\n")

    def cmd(self, c, **k):
        self.f.write(json.dumps(dict(k, cmd=c)) + "\n")
        self.f.flush()
        return json.loads(self.f.readline())

    def state(self):
        return self.cmd("state")

    def hits(self):
        return [h["id"] for h in self.cmd("hits")]

    def click(self, i, name="click"):
        time.sleep(0.12)  # the image the click is aimed at
        r = self.cmd(name, id=i)
        if "error" in r:
            check("a click on " + i, False, r)
        time.sleep(0.12)

    def until(self, f, what):
        end = time.time() + 15
        while time.time() < end:
            st = self.state()
            if f(st):
                return st
            time.sleep(0.05)
        check(what, False, json.dumps(st))
        return st

    def choose(self, button, folder):
        self.cmd("env", key="PLUME_TEST_FOLDER", value=folder)
        self.click(button)

    def done(self):
        self.cmd("wait", timeout=60)
        return self.state()

    def said(self):
        return [x for x in self.state()["log"] if x.startswith("notify")]

    def shot(self, name):
        if PICS:
            time.sleep(0.4)
            out = os.path.join(PICS, name + ".bmp")
            if os.path.exists(out):
                os.remove(out)
            self.cmd("shot", file=out)
            end = time.time() + 5
            while not os.path.exists(out) and time.time() < end:
                time.sleep(0.05)

    def quit(self):
        self.cmd("quit")
        try:
            self.p.wait(8)
        except subprocess.TimeoutExpired:
            self.p.kill()  # this TEST instance only


app = None
try:
    # a new PC: no plan, and the drive of the old one
    before = tree(DRIVE)
    app = App()
    app.click("Nav(Restore)")
    app.shot("restore-empty")
    app.choose("ROpen", os.path.join(T, "Empty"))
    st = app.until(lambda s: s["toast"], "a folder without backups is said")
    check("a folder without backups: said, nothing opened", not st["restore"]["others"] and st["restore"]["browse"] == "Idle", st["restore"])
    app.choose("ROpen", DRIVE)
    st = app.until(lambda s: len(s["restore"]["snaps"]) == 2 and s["restore"]["rows"], "the backups of the other PC")
    check("the drive of another PC shows its two plans", st["restore"]["others"] == ["Papers", "Pictures"] and st["restore"]["other"] == 0, st["restore"])
    app.click("Row(0)")
    st = app.until(lambda s: s["restore"]["sel"] == 0, "the folder is chosen")
    check("it has no place of its own on this PC", st["restore"]["place"] is None, st["restore"])
    app.shot("restore-others")
    app.choose("RestoreTo", BACK)
    app.done()
    check("a whole folder comes back where one chooses", (read(os.path.join(BACK, "Work", "report.txt")), read(os.path.join(BACK, "Work", "letters", "a.txt"))) == ("second", "a letter"), tree(BACK))
    app.click("Field(Find)")
    app.cmd("type", text="report")
    st = app.until(lambda s: s["restore"]["list"] and not s["restore"]["list"]["busy"] and s["restore"]["list"]["items"], "search")
    app.cmd("key", vk=13)
    st = app.until(lambda s: len(s["restore"]["history"]) == 2, "both versions of the file")
    check("the search and the versions work there too", st["restore"]["sel"] == 0, st["restore"])
    app.click("ROther(1)")
    st = app.until(lambda s: s["restore"]["other"] == 1 and s["restore"]["snaps"] and s["restore"]["rows"], "the other plan")
    check("the mirror of the other plan", [x["kind"] for x in st["restore"]["snaps"]] == ["Mirror"], st["restore"]["snaps"])
    check("nothing was written on that drive", tree(DRIVE) == before)

    # what cannot be put back is listed, and stays until it is closed
    blocked = os.path.join(T, "Blocked")
    os.makedirs(os.path.join(blocked, "Work", "report.txt"))
    app.click("ROther(0)")
    app.until(lambda s: s["restore"]["other"] == 0 and s["restore"]["rows"], "the first again")
    app.click("Row(0)")
    app.choose("RestoreTo", blocked)
    st = app.done()
    check("a file that could not be put back is named", len(st["not_back"]) == 1 and st["not_back"][0][0].endswith("report.txt") and st["errors_open"], st["not_back"])
    check("the others are there", read(os.path.join(blocked, "Work", "letters", "a.txt")) == "a letter")
    app.shot("restore-errors")
    app.click("ErrorsClose")
    st = app.state()
    check("closed", not st["errors_open"] and not st["not_back"], st["not_back"])

    # the folder of one's own plan is shown as the plan's
    app.click("Nav(Plans)")
    app.click("NewPlan")
    app.choose("AddSource", DOCS)
    app.until(lambda s: s["draft"]["sources"] == [DOCS], "the folder")
    app.choose("ChooseDest", SECOND)
    app.until(lambda s: s["draft"]["dest"] == SECOND, "the destination")
    app.click("Save")
    app.until(lambda s: s["draft"] is None, "saved")
    # (every day from noon: in the afternoon the schedule starts it by itself, a moment later)
    end = time.time() + 3
    while time.time() < end and not app.state()["plans"][0]["last_ok"]:
        time.sleep(0.1)
    st = app.done()
    if not st["plans"][0]["last_ok"]:
        app.click("Run(0)")
        app.done()
    app.click("Nav(Restore)")
    app.until(lambda s: s["restore"]["other"] == 0, "still the other backups")
    app.choose("ROpen", SECOND)
    st = app.until(lambda s: s["restore"]["other"] is None and s["restore"]["snaps"], "the plan's own backups")
    check("one's own backups are the plan's, not another's", st["restore"]["others"] == ["Papers", "Pictures"] and st["restore"]["plan"] == 0, st["restore"])
    app.click("Row(0)")
    st = app.until(lambda s: s["restore"]["place"], "their place")
    check("and they have their place", st["restore"]["place"] == DOCS, st["restore"]["place"])
    app.shot("restore-plans-and-others")
    app.quit()

    # files that are only in the cloud
    cloud = os.path.join(DOCS, "online.txt")
    put(cloud, "only online")
    assert k32.SetFileAttributesW(cloud, 0x1000)
    dest = os.path.join(T, "Cloud")
    os.makedirs(dest)
    plans([plan(1, "Docs", dest)], {})
    app = App()
    app.click("Run(0)")
    st = app.done()
    check("a file only in the cloud is left out, and asked about", st["states"] == ["Cloud(1)"] and st["plans"][0]["cloud"] is None and st["plans"][0]["last"]["report"]["cloud"] == 1, st["plans"])
    top = lambda d=dest, name="Docs": sorted(x for x in os.listdir(os.path.join(d, "Plume Backup", name, "versions")) if not x.endswith(".partial"))
    held = lambda v: sorted(os.listdir(os.path.join(dest, "Plume Backup", "Docs", "versions", v, "Documents")))
    check("the others are backed up", held(top()[-1]) == ["d0.txt", "d1.txt", "d2.txt"], held(top()[-1]))
    check("said once near the clock", len(app.said()) == 1, app.said())
    app.shot("cloud-question")
    app.click("Run(0)")
    app.done()
    check("a second backup does not say it again by a message", len([x for x in app.said() if "OneDrive" in x]) == 1, app.said())
    app.click("CloudNo(0)")
    st = app.state()
    check("leave them out: no more a trouble", st["states"] == ["Fresh"] and st["plans"][0]["cloud"] is False, st["states"])
    app.click("Edit(0)")
    app.cmd("wheel", x=600, y=400, dy=-30)
    app.until(lambda s: "Cloud" in app.hits(), "the setting")
    app.shot("editor-cloud")
    app.click("Cloud")
    app.click("Save")
    app.until(lambda s: s["draft"] is None, "saved")
    app.click("Run(0)")
    st = app.done()
    check("then backed up when it is wanted", "online.txt" in held(top()[-1]) and st["plans"][0]["last"]["report"]["cloud"] == 0, held(top()[-1]))
    app.quit()
    k32.SetFileAttributesW(cloud, 0x80)
    os.remove(cloud)

    # another destination: the last backup is not there
    a, b = os.path.join(T, "A"), os.path.join(T, "B")
    os.makedirs(a), os.makedirs(b)
    plans([plan(1, "Hand", a), plan(2, "Hours", a, schedule="hourly")], {})
    app = App()
    st = app.until(lambda s: s["plans"][1]["last_ok"], "the plan of every hour runs")
    app.click("Run(0)")
    st = app.done()
    check("both are up to date", st["states"] == ["Fresh", "Fresh"], st["states"])
    for i in (0, 1):
        app.click("Edit(%d)" % i)
        app.choose("ChooseDest", b)
        app.until(lambda s: s["draft"]["dest"] == b, "the destination")
        app.click("Save")
        app.until(lambda s: s["draft"] is None, "saved")
    st = app.until(lambda s: s["states"][1] == "Fresh" and not s["running"], "the plan of every hour is backed up there at once")
    check("a plan by hand says it is not backed up there", st["states"][0] == "Changed", st["states"])
    check("the other one is there already", os.path.isdir(os.path.join(b, "Plume Backup", "Hours")) and len(top(b, "Hours")) == 1)
    app.shot("changed")
    app.click("Run(0)")
    st = app.done()
    check("then it is", st["states"][0] == "Fresh" and len(top(b, "Hand")) == 1, st["states"])
    app.quit()

    # a plan deleted while it runs
    many = os.path.join(T, "Many")
    for i in range(1500):
        put(os.path.join(many, "%d" % (i % 20), "%d.txt" % i), "x" * 3000)
    plans([plan(1, "Many", a, sources=[many])], {})
    app = App()
    app.click("Run(0)")
    app.until(lambda s: s["running"], "it runs")
    app.click("Edit(0)")
    app.click("Delete")
    app.click("DeleteYes")
    st = app.done()
    kept = json.load(open(PLANS))
    check("a plan deleted while it runs leaves nothing behind", not st["plans"] and not kept["plans"] and not kept["states"], kept)
    check("nor a message without a name", not app.said(), app.said())
    app.quit()

    # a destination away for nine days, for a plan of every day; two that have nothing to say
    gone = os.path.join(T, "not there")
    plans([plan(1, "Docs", gone, schedule="daily"), plan(2, "Hand", gone), plan(3, "Lately", gone, schedule="daily")],
          {"1": ran(9 * DAY), "2": ran(9 * DAY), "3": ran(2 * DAY)})
    app = App()
    app.until(lambda s: s["states"][0] == "Away", "the destination that is not there")
    check("nothing is said at once: a drive may take its time", not app.said(), app.said())
    app.cmd("env", key="PLUME_TEST_SETTLED", value="1")
    app.cmd("schedules")
    app.until(lambda s: app.said(), "said")
    for _ in range(3):
        app.cmd("schedules")
        time.sleep(0.4)
    said = app.said()
    check("a week without a backup is said, once", len(said) == 1 and "9" in said[0] and "Docs" in said[0], said)
    check("and kept for the next start", json.load(open(PLANS))["states"]["1"]["told"] >= now)
    app.quit()

    # a failure that comes back at each try of the schedule
    plans([plan(1, "Lost", a, schedule="daily", sources=[os.path.join(T, "no folder")]), plan(2, "New", a, schedule="daily", sources=[os.path.join(T, "no folder")])],
          {"1": ran(1200, False, "source_missing:" + os.path.join(T, "no folder"), told=now - 3600, last_ok=now - 3 * DAY), "2": ran(1200, True, last_ok=now - 3 * DAY)})
    app = App()
    st = app.until(lambda s: len([x for x in s["log"] if x.startswith("failed")]) == 2, "both failed")
    said = app.said()
    check("the same failure again is not said, a new one is", len(said) == 1 and "New" in said[0], (said, st["log"]))
    app.click("Run(0)")
    app.done()
    check("asked for by hand, it is always said", len(app.said()) == 2 and "Lost" in app.said()[1], app.said())
    app.quit()
    app = None
finally:
    if app and app.p.poll() is None:
        app.p.kill()  # this TEST instance only
        app.p.wait(5)
    shutil.rmtree(T, ignore_errors=True)
print(("ALL %d PASS" % n) if not bad else "SOME FAILED")
sys.exit(1 if bad else 0)
