# Drives the window of Plume Backup through its test hook: an encrypted plan made with a password, its recovery text, what
# is at the destination, a restore on this PC, on another one with the password then with the recovery text, a key this
# Windows account cannot read any more, the app closed while the plan is being saved. Invented folders in a temporary
# folder: the real mouse, keyboard, clipboard, settings, tray and registry are not touched.
#   cargo build --profile fast -p plume-backup --features test-hook
#   python apps/backup/tests/ui/test_encrypted.py     (BACKUP_EXE: another build, BACKUP_PORT, BACKUP_PICS: a folder for
#                                                      pictures, BACKUP_LANG, BACKUP_THEME)
import json, os, shutil, socket, subprocess, sys, tempfile, time

HERE = os.path.dirname(os.path.abspath(__file__))
EXE = os.environ.get("BACKUP_EXE") or os.path.join(HERE, "..", "..", "..", "..", "target", "fast", "plume-backup.exe")
PORT = int(os.environ.get("BACKUP_PORT") or 47725)
PICS = os.environ.get("BACKUP_PICS")
LANG = os.environ.get("BACKUP_LANG", "en")
T = tempfile.mkdtemp(prefix="plume-backup-encrypted-")
DOCS, DRIVE, BACK, DATA, OTHER = (os.path.join(T, x) for x in ("Documents", "Drive", "Back", "data", "other pc"))
PASS = "lampe v\u00e9lo 42"
bad = []
n = 0


def check(what, ok, more=""):
    global n
    n += 1
    print(("PASS " if ok else "FAIL ") + what + ("" if ok else "   " + str(more)[:900]))
    if not ok:
        bad.append(what)


def put(path, data):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(data)


def whole(top):
    return {os.path.relpath(os.path.join(d, f), top): open(os.path.join(d, f), "rb").read() for d, _, fs in os.walk(top) for f in fs}


FILES = {"letter.txt": b"dear friend, the secret is out", "photo.bin": bytes(range(256)) * 1100, os.path.join("deep", "er", "note.txt"): b"a note", "empty.txt": b""}
for name, data in FILES.items():
    put(os.path.join(DOCS, name), data)
for d in (DRIVE, BACK, DATA, OTHER, os.path.join(T, "local")):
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

    def reach(self, i, name="click"):
        """A click on an element of the long page of a plan, wherever it is."""
        for dy in [0] + [-3] * 12 + [3] * 16:
            if dy:
                self.cmd("wheel", x=700, y=400, dy=dy)
                time.sleep(0.12)
            if i in self.hits():
                return self.click(i, name)
        check("reach " + i, False, self.hits())

    def write(self, field, text):
        self.reach("Field(%s)" % field)
        time.sleep(0.1)
        self.cmd("type", text=text)
        self.cmd("key", vk=0x1B)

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


def new_plan(app, password, again):
    app.click("NewPlan")
    app.choose("AddSource", DOCS)
    app.until(lambda s: s["draft"]["sources"] == [DOCS], "the folder")
    app.choose("ChooseDest", DRIVE)
    app.until(lambda s: s["draft"]["dest"] == DRIVE, "the destination")
    app.reach("Sched(Manual)")
    app.reach("Encrypt")
    app.write("Pass", password)
    app.write("Again", again)


def open_drive(app):
    app.click("Nav(Restore)")
    app.choose("ROpen", DRIVE)
    return app.until(lambda s: s["restore"]["snaps"] and s["restore"]["rows"], "the backups on the drive")


app = None
try:
    app = App()
    new_plan(app, "short", "short")
    app.click("Save")
    st = app.until(lambda s: s["toast"], "said")
    check("a password too short is refused", "8" in st["toast"] and not st["plans"], st["toast"])
    app.write("Pass", PASS)
    app.write("Again", PASS + "x")
    app.click("Save")
    st = app.until(lambda s: "8" not in (s["toast"] or "8"), "said")
    check("two different passwords are refused", not st["plans"] and st["draft"], st["toast"])
    app.write("Again", PASS)
    app.shot("editor-encrypt")
    app.click("Save")
    st = app.until(lambda s: s["recovery"], "the recovery text")
    code = st["recovery"]
    check("the plan is saved, encrypted, and its recovery text is shown", st["plans"][0]["encrypted"] and len(code) == 69, st["plans"])
    app.shot("recovery")
    check("nothing behind it can be clicked", set(app.hits()) == {"Inert", "RecoverySave", "RecoveryClose", "Min", "Max", "Close"}, app.hits())
    kept = os.path.join(T, "recovery.txt")
    app.cmd("env", key="PLUME_TEST_SAVE", value=kept)
    app.click("RecoverySave")
    app.until(lambda s: "recovery saved true" in s["log"], "saved")
    text = open(kept, encoding="utf-8-sig").read()
    check("it is saved as a text to print", code in text and "Plume Backup" in text, text)
    app.click("RecoveryClose")
    check("closed", app.state()["recovery"] is None)
    app.click("Run(0)")
    st = app.done()
    check("the first backup is done", st["plans"][0]["last"]["ok"] and st["plans"][0]["last"]["report"]["copied"] == 4, st["plans"][0]["last"])
    app.shot("plans")
    put(os.path.join(DOCS, "letter.txt"), b"dear friend, another secret")
    app.click("Run(0)")
    st = app.done()
    check("the second one copies only what changed", st["plans"][0]["last"]["report"]["copied"] == 1 and st["plans"][0]["last"]["report"]["linked"] == 3, st["plans"][0]["last"])

    there = whole(DRIVE)
    words = (b"secret", b"a note", FILES["photo.bin"][:64], PASS.encode(), code.encode(), code.replace("-", "").encode())
    check("no content, password nor recovery text on the drive", len(there) > 8 and not any(w in d for w in words for d in there.values()), list(there))
    check("a word for who opens that folder", any(p.endswith("READ ME.txt") for p in there), list(there))
    data = whole(DATA)
    check("nor in the app's own files", not any(w in d for w in words for d in data.values()), list(data))
    check("nor in what it notes", not any(PASS in x or code in x for x in app.state()["log"]))

    # on this PC: nothing is asked
    now = {k: v for k, v in whole(DOCS).items()}
    os.remove(os.path.join(DOCS, "photo.bin"))
    shutil.rmtree(os.path.join(DOCS, "deep"))
    app.click("Nav(Restore)")
    st = app.until(lambda s: len(s["restore"]["snaps"]) == 2 and s["restore"]["rows"], "the two versions")
    check("nothing is asked on this PC", not st["restore"]["closed"], st["restore"])
    app.click("Row(0)")
    app.until(lambda s: s["restore"]["place"], "its place")
    app.click("RestoreHere")
    st = app.done()
    check("what was lost is back in its place", whole(DOCS) == now and not st["not_back"], (list(whole(DOCS)), st["log"][-2:]))
    app.click("Nav(Plans)")
    app.click("Edit(0)")
    app.reach("Recovery")
    st = app.until(lambda s: s["recovery"], "shown again")
    check("the plan shows the same recovery text again", st["recovery"] == code)
    app.cmd("keydown", vk=0x1B)
    st = app.state()
    check("Esc closes it, not the editor", st["recovery"] is None and st["draft"])
    app.cmd("wheel", x=700, y=400, dy=-4)
    app.shot("editor-encrypted")
    app.click("Cancel")
    app.quit()

    # another PC: the drive, and the password
    before = whole(DRIVE)
    app = App(PLUME_BACKUP_DIR=OTHER)
    st = open_drive(app)
    check("another PC asks for the password", st["restore"]["closed"] and not st["plans"], st["restore"])
    app.click("Row(0)")
    app.shot("restore-closed")
    check("nothing can be restored before", not any(h.startswith("Restore") for h in app.hits()), app.hits())
    app.click("Field(Unlock)")
    app.cmd("type", text="another password")
    app.click("Unlock")
    app.done()
    st = app.until(lambda s: "not opened" in s["log"], "refused")
    check("a wrong password is said", st["restore"]["closed"] and st["toast"], st["toast"])
    app.click("Field(Unlock)")
    app.cmd("type", text=PASS)
    app.cmd("key", vk=13)
    st = app.until(lambda s: not s["restore"]["closed"], "opened")
    check("the password opens them", "opened" in st["log"], st["log"])
    app.click("Row(0)")
    app.until(lambda s: s["restore"]["sel"] == 0, "chosen")
    app.choose("RestoreTo", BACK)
    st = app.done()
    check("every file comes back as it was", whole(os.path.join(BACK, "Documents")) == now and not st["not_back"], (list(whole(BACK)), st["not_back"]))
    app.quit()
    app = App(PLUME_BACKUP_DIR=OTHER)
    open_drive(app)
    app.click("Field(Unlock)")
    app.cmd("type", text=code.lower().replace("-", " "))
    app.click("Unlock")
    app.until(lambda s: not s["restore"]["closed"], "opened with the recovery text")
    check("closed at the next start, the recovery text opens them too", True)
    # an older version of one file
    app.click("Snap(1)")
    app.until(lambda s: s["restore"]["snap"] == 1 and s["restore"]["rows"], "the first version")
    app.click("Row(0)", "dblclick")
    st = app.until(lambda s: s["restore"]["path"] and len(s["restore"]["rows"]) == 4, "the folder")
    row = [r["name"] for r in st["restore"]["rows"]].index("letter.txt")
    check("the sizes are the ones of the contents", st["restore"]["rows"][row]["size"] == len(FILES["letter.txt"]), st["restore"]["rows"])
    app.click("Row(%d)" % row)
    app.choose("RestoreTo", os.path.join(T, "local"))
    app.done()
    check("the first version of a file comes back", open(os.path.join(T, "local", "letter.txt"), "rb").read() == FILES["letter.txt"])
    check("nothing was written on the drive", whole(DRIVE) == before)
    app.quit()

    # the key of this PC does not read any more (another Windows account)
    f = os.path.join(DATA, "plans.json")
    j = json.load(open(f, encoding="utf-8"))
    j["plans"][0]["key"] = j["plans"][0]["key"][:-8] + "00000000"
    json.dump(j, open(f, "w", encoding="utf-8"))
    app = App()
    app.click("Run(0)")
    st = app.done()
    check("a key that does not read: the backup says it, nothing is written in clear", st["plans"][0]["last"]["fail"] == "locked" and whole(DRIVE) == before, st["plans"][0]["last"])
    app.shot("plan-locked")
    app.click("Open(0)")
    app.until(lambda s: s["restore"]["closed"] and s["restore"]["rows"], "asked")
    app.click("Field(Unlock)")
    app.cmd("type", text=PASS)
    app.cmd("key", vk=13)
    app.until(lambda s: not s["restore"]["closed"], "opened")
    app.click("Nav(Plans)")
    app.click("Run(0)")
    st = app.done()
    check("the password typed once, the backup runs again", st["plans"][0]["last"]["ok"] and st["plans"][0]["last"]["report"]["copied"] == 0, st["plans"][0]["last"])

    # the app is closed while a plan to encrypt is being saved
    app.cmd("env", key="PLUME_TEST_SLOW", value="4000")
    new_plan(app, PASS, PASS)
    app.click("Save")
    app.quit()
    j = json.load(open(f, encoding="utf-8"))["plans"]
    check("closed while it is saved: the plan is kept with its key", len(j) == 2 and j[1].get("lock") and j[1].get("key"), j)
    app = App()
    app.click("Run(1)")
    st = app.done()
    check("and its backup is encrypted, in a folder of its own", st["plans"][1]["last"]["ok"] and not any(b"secret" in d for d in whole(DRIVE).values()) and st["plans"][0]["folder"] != st["plans"][1]["folder"], st["plans"])
    app.quit()
    app = None
finally:
    if app and app.p.poll() is None:
        app.p.kill()  # this TEST instance only
        app.p.wait(5)
    shutil.rmtree(T, ignore_errors=True)
print(("ALL %d PASS" % n) if not bad else "SOME FAILED")
sys.exit(1 if bad else 0)
