# Drives the window of Plume Backup through its test hook: plans made, deleted and made again, a destination chosen
# again, plans.json held by another program. Invented folders in a temporary folder: the real mouse, keyboard, settings
# and tray are not touched.
#   cargo build --profile fast -p plume-backup --features test-hook
#   python apps/backup/tests/ui/test_plans.py          (BACKUP_EXE: another build, BACKUP_PORT)
import ctypes, json, os, shutil, socket, subprocess, sys, tempfile, time
from ctypes import wintypes

HERE = os.path.dirname(os.path.abspath(__file__))
EXE = os.environ.get("BACKUP_EXE") or os.path.join(HERE, "..", "..", "..", "..", "target", "fast", "plume-backup.exe")
PORT = int(os.environ.get("BACKUP_PORT") or 47723)
T = tempfile.mkdtemp(prefix="plume-backup-plans-")
PHOTOS, DOCS, DEST, DATA = (os.path.join(T, n) for n in ("Photos", "Documents", "Drive", "data"))
PLANS = os.path.join(DATA, "plans.json")
BACKUPS = os.path.join(DEST, "Plume Backup")
bad = []
n = 0
k32 = ctypes.WinDLL("kernel32", use_last_error=True)
k32.CreateFileW.restype = wintypes.HANDLE
k32.CreateFileW.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p, wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE]
k32.CloseHandle.argtypes = [wintypes.HANDLE]


def check(what, ok, more=""):
    global n
    n += 1
    print(("PASS " if ok else "FAIL ") + what + ("" if ok else "   " + str(more)[:700]))
    if not ok:
        bad.append(what)


def hold(path):
    """The file opened without sharing, as another program can."""
    h = k32.CreateFileW(path, 0x80000000, 0, None, 3, 0, None)
    assert h != wintypes.HANDLE(-1).value, ctypes.get_last_error()
    return h


for d in (PHOTOS, DOCS, DEST, DATA, os.path.join(T, "local")):
    os.makedirs(d)
for i in range(3):
    open(os.path.join(PHOTOS, "p%d.jpg" % i), "w").write("photo %d" % i)
open(os.path.join(DOCS, "a.txt"), "w").write("a")
env = {k: v for k, v in os.environ.items() if not k.startswith("PLUME_")}
env.update(PLUME_BACKUP_DIR=DATA, PLUME_BACKUP_NOACTIVATE="1", PLUME_BACKUP_RUN_KEY=r"Software\PlumeSuiteTest\Run", LOCALAPPDATA=os.path.join(T, "local"),
           PLUME_SUITE_LANG="en", PLUME_SUITE_THEME="dark", PLUME_SUITE_GLASS="0")


class App:
    def __init__(self):
        self.p = subprocess.Popen([EXE], env=dict(env, PLUME_BACKUP_TEST_PORT=str(PORT)))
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

    def click(self, i):
        time.sleep(0.12)  # the image the click is aimed at
        r = self.cmd("click", id=i)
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

    def new_plan(self, source):
        self.click("NewPlan")
        self.choose("AddSource", source)
        self.until(lambda s: s["draft"]["sources"] == [source], "the folder")
        self.choose("ChooseDest", DEST)
        self.until(lambda s: s["draft"]["dest"] == DEST, "the destination")
        self.click("Save")
        return self.until(lambda s: s["draft"] is None and s["view"] == "Plans", "saved")

    def run(self, i):
        self.click("Run(%d)" % i)
        self.cmd("wait", timeout=30)

    def quit(self):
        self.cmd("quit")
        try:
            self.p.wait(8)
        except subprocess.TimeoutExpired:
            self.p.kill()  # this TEST instance only


def cli(*args):
    r = subprocess.run([EXE, *args], env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=60)
    return r.returncode, (r.stdout + r.stderr).decode("utf-8", "replace").strip()


app = None
try:
    app = App()
    st = app.new_plan(PHOTOS)
    p = st["plans"][0]
    check("a new plan is saved with its folder and its drive", p["name"] == "Backup 1" and p["folder"] == "Backup 1" and p["serial"], p)
    check("it is said", st["toast"] == "Plan “Backup 1” saved", st["toast"])
    # (a daily plan: it may already be running)
    app.cmd("wait", timeout=30)
    app.run(0)
    st = app.until(lambda s: s["plans"][0]["last_ok"], "backed up")
    owner = json.load(open(os.path.join(BACKUPS, "Backup 1", ".plume-backup-owner.json")))
    check("its folder has its name on it", owner["plan"] == p["id"] and owner["machine"], owner)

    # the plan goes, another one gets its name
    app.click("Edit(0)")
    app.click("Delete")
    app.click("DeleteYes")
    app.until(lambda s: not s["plans"], "deleted")
    st = app.new_plan(DOCS)
    check("a new plan of the same name leaves the backups of the old one alone", st["plans"][0]["name"] == "Backup 1" and st["plans"][0]["folder"] == "Backup 1 (2)", st["plans"])
    app.cmd("wait", timeout=30)
    app.run(0)
    old = os.path.join(BACKUPS, "Backup 1", "versions")
    v = sorted(os.listdir(old))
    check("the photos are where they were", all(os.path.isfile(os.path.join(old, x, "Photos", "p%d.jpg" % i)) for x in v for i in range(3)) and v
          and not os.path.exists(os.path.join(BACKUPS, "Backup 1", "deleted")), v)

    # the same folder chosen again: the drive that is there now
    app.click("Edit(0)")
    app.choose("ChooseDest", DEST)
    app.until(lambda s: s["draft"]["dest"] == DEST, "the destination")
    app.click("Save")
    st = app.until(lambda s: s["draft"] is None, "saved")
    check("the same destination chosen again keeps the plan's folder", st["plans"][0]["serial"] == p["serial"] and st["plans"][0]["folder"] == "Backup 1 (2)", st["plans"])
    # cancelled: nothing changes
    app.click("Edit(0)")
    app.click("Field(Name)")
    app.cmd("type", text="Other")
    app.click("Cancel")
    st = app.state()
    check("cancelled: the name stays", st["plans"][0]["name"] == "Backup 1" and len(st["plans"]) == 1, st["plans"])

    # plans.json cannot be written: said, nothing lost, tried again
    os.mkdir(os.path.join(DATA, "plans.tmp"))
    app.click("Edit(0)")
    app.click("Field(Name)")
    app.cmd("type", text="Papers")
    app.click("Save")
    st = app.until(lambda s: s["toast"] and "plans.json" in s["toast"], "the failure is said")
    check("a plan that could not be saved stays in the editor", st["draft"] and st["draft"]["name"] == "Papers" and st["plans"][0]["name"] == "Backup 1", st["draft"])
    os.rmdir(os.path.join(DATA, "plans.tmp"))
    app.click("Save")
    st = app.until(lambda s: s["draft"] is None, "saved")
    check("then it is saved", st["plans"][0]["name"] == "Papers" and len(st["plans"]) == 1 and json.load(open(PLANS))["plans"][0]["name"] == "Papers", st["plans"])

    # a destination that takes its time: cancelled, then saved again with other words: the last ones count
    app.cmd("env", key="PLUME_TEST_SLOW", value="1500")
    for name, then in (("First words", "Cancel"), ("Papers", None)):
        app.click("Edit(0)")
        app.choose("ChooseDest", DEST)
        app.click("Field(Name)")
        app.cmd("type", text=name)
        app.click("Save")
        if then:
            check("the window answers while the plan is saved", app.state()["draft"]["name"] == name)
            app.click(then)
    st = app.until(lambda s: s["draft"] is None, "saved")
    time.sleep(1.8)
    st = app.state()
    check("cancelled, then saved again: the last words are kept", st["plans"][0]["name"] == "Papers" and not [x for x in st["log"] if "First words" in x], st["plans"])

    # the app is closed before the destination answered: the plan is kept
    app.cmd("env", key="PLUME_TEST_SLOW", value="6000")
    app.click("NewPlan")
    app.click("Field(Name)")
    app.cmd("type", text="Papers")
    app.choose("AddSource", PHOTOS)
    app.until(lambda s: s["draft"]["sources"] == [PHOTOS], "the folder")
    app.choose("ChooseDest", DEST)
    app.click("Save")
    app.quit()
    kept = json.load(open(PLANS))["plans"]
    check("closed while a plan is saved: it is kept", [x["name"] for x in kept] == ["Papers", "Papers"] and kept[1]["folder"] == "Papers", kept)
    app = App()
    app.cmd("wait", timeout=30)
    app.click("Edit(1)")
    app.click("Delete")
    app.click("DeleteYes")

    # the drive was away when the plan was made, and comes back while the plan is open in the editor
    drive, away = os.path.join(T, "Stick"), os.path.join(T, "Away")
    twice = os.path.join(drive, "Plume Backup", "Twice", "versions")
    os.makedirs(os.path.join(twice, "v1", "Photos"))
    json.dump({"time": 5, "complete": True, "sources": [["Photos", PHOTOS]]}, open(os.path.join(twice, "v1", ".plume-backup.json"), "w"))
    os.rename(drive, away)
    app.click("NewPlan")
    app.click("Field(Name)")
    app.cmd("type", text="Twice")
    app.choose("AddSource", DOCS)
    app.until(lambda s: s["draft"]["sources"] == [DOCS], "the folder")
    app.choose("ChooseDest", drive)
    app.click("Save")
    st = app.until(lambda s: s["draft"] is None, "saved")
    first = st["plans"][1]["folder"]
    app.click("Edit(1)")
    os.rename(away, drive)
    r = cli("--run-plan", "Twice")
    mid = app.state()["plans"][1]["folder"]
    app.click("Save")
    st = app.until(lambda s: s["draft"] is None, "saved")
    check("the folder a run chose stays when the editor saves", (r[0], first, mid, st["plans"][1]["folder"]) == (0, "Twice", "Twice (2)", "Twice (2)"), (r, first, mid, st["plans"][1]))
    check("the other plan's backups are alone", os.listdir(twice) == ["v1"], os.listdir(twice))
    app.click("Edit(1)")
    app.click("Delete")
    app.click("DeleteYes")

    # a request of another app, handed to the window
    src = os.path.join(T, "Snapshots")
    os.makedirs(src)
    dest = os.path.join(T, "Boost backups")
    r = cli("--ensure-plan", "Plume Boost settings", "--source", src, "--dest", dest, "--keep", "60")
    check("the window makes the plan", r[0] == 0 and os.path.isdir(dest) and [x["name"] for x in app.state()["plans"]] == ["Papers", "Plume Boost settings"], r)
    r = cli("--ensure-plan", "Plume Boost settings", "--source", src, "--dest", dest)
    check("twice: one plan", r[0] == 0 and "already" in r[1] and len(app.state()["plans"]) == 2, r)
    r = cli("--run-plan", "Plume Boost settings")
    check("it runs", r[0] == 0 and os.path.isdir(os.path.join(dest, "Plume Backup", "Plume Boost settings", "versions")), r)
    app.quit()

    # the same without a window, while another program holds plans.json
    whole = open(PLANS, "rb").read()
    h = hold(PLANS)
    r = cli("--ensure-plan", "Third", "--source", src, "--dest", dest)
    k32.CloseHandle(h)
    check("held: refused, the plans are as they were", r[0] == 1 and "plans.json" in r[1] and open(PLANS, "rb").read() == whole, r)
    r = cli("--ensure-plan", "Third", "--source", src, "--dest", dest)
    check("released: added to the others", r[0] == 0 and [x["name"] for x in json.load(open(PLANS))["plans"]] == ["Papers", "Plume Boost settings", "Third"], r)

    # the window opens while it is held
    whole = open(PLANS, "rb").read()
    h = hold(PLANS)
    app = App()
    st = app.state()
    check("held at the start: said", not st["plans"] and st["toast"] and "plans.json" in st["toast"], st["toast"])
    r = cli("--ensure-plan", "Third", "--source", DOCS, "--dest", dest)
    check("a request is refused meanwhile", r[0] == 1 and "plans.json" in r[1], r)
    app.click("Nav(Restore)")
    k32.CloseHandle(h)
    check("not written over", open(PLANS, "rb").read() == whole)
    app.cmd("devices")
    st = app.until(lambda s: len(s["plans"]) == 3, "the plans come back")
    check("they come back by themselves", [x["name"] for x in st["plans"]] == ["Papers", "Plume Boost settings", "Third"] and st["plans"][0]["last_ok"], st["plans"])
    st = app.until(lambda s: s["restore"]["snaps"], "the backups are listed")
    check("the restore page, open meanwhile, shows them", st["restore"]["browse"] == "Ready", st["restore"])
    check("nothing was set aside", not [x for x in os.listdir(DATA) if x.endswith(".bad")], os.listdir(DATA))
    app.quit()
    app = None
finally:
    if app and app.p.poll() is None:
        app.p.kill()  # this TEST instance only
        app.p.wait(5)
    shutil.rmtree(T, ignore_errors=True)
print(("ALL %d PASS" % n) if not bad else "SOME FAILED")
sys.exit(1 if bad else 0)
