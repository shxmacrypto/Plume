# Drives the window of Plume Backup through its test hook, with invented folders in a temporary folder: the real mouse,
# keyboard, settings, tray and registry are not touched.
#   cargo build --profile fast -p plume-backup --features test-hook
#   python apps/backup/tests/ui/test_window.py          (BACKUP_EXE: another build,
#                                                           BACKUP_PICS: a folder for pictures, BACKUP_LANG, BACKUP_THEME)
import json, os, shutil, socket, subprocess, sys, tempfile, time

HERE = os.path.dirname(os.path.abspath(__file__))
EXE = os.environ.get("BACKUP_EXE") or os.path.join(HERE, "..", "..", "..", "..", "target", "fast", "plume-backup.exe")
PORT = int(os.environ.get("BACKUP_PORT") or 47722)
T = tempfile.mkdtemp(prefix="plume-backup-ui-")
SRC, DEST, DATA = (os.path.join(T, n) for n in ("Docs", "Drive", "data"))
bad = []
n = 0


def check(what, ok, more=""):
    global n
    n += 1
    print(("PASS " if ok else "FAIL ") + what + ("" if ok else "   " + str(more)[:600]))
    if not ok:
        bad.append(what)


def put(rel, text):
    p = os.path.join(SRC, rel)
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p, "w") as f:
        f.write(text)
    return p


def plan(i, name, dest, **k):
    return dict({"id": i, "name": name, "folder": name, "sources": [SRC], "dest": dest, "schedule": "manual", "hour": 12, "mode": "versions"}, **k)


for d in (SRC, DEST, DATA, os.path.join(T, "local")):
    os.makedirs(d)
report = put("Work/report.txt", "first")
put("Work/notes.txt", "notes")
put("Work/old draft.txt", "leaves soon")
now = int(time.time())
left = {"files": 5, "copied": 1, "errors": [[r"C:\Docs\open.txt", "in use"]]}
# a plan stopped by a full destination, which holds five versions
full = os.path.join(T, "Full drive")
for k in range(5):
    v = os.path.join(full, "Plume Backup", "Full", "versions", "2026-01-0%d 12-00-00" % (k + 1))
    os.makedirs(os.path.join(v, "Docs"))
    json.dump({"plan": "Full", "time": now - 86400 * (9 - k), "sources": [["Docs", SRC]], "files": 0, "complete": True}, open(os.path.join(v, ".plume-backup.json"), "w"))
json.dump({"plans": [plan(1, "Docs", DEST), plan(2, "Away", os.path.join(T, "not there"), schedule="daily"), plan(3, "Left out", DEST), plan(4, "Full", full)],
           "states": {"3": {"last_ok": now - 60, "last_try": now - 60, "last": {"time": now - 60, "ok": True, "report": left, "fail": ""}},
                      "4": {"last_ok": now - 90000, "last_try": now - 60, "last": {"time": now - 60, "ok": False, "report": dict(left, errors=[]), "fail": "dest_full"}}}},
          open(os.path.join(DATA, "plans.json"), "w"))
env = {k: v for k, v in os.environ.items() if not k.startswith("PLUME_")}
env.update(PLUME_BACKUP_DIR=DATA, PLUME_BACKUP_TEST_PORT=str(PORT), PLUME_BACKUP_NOACTIVATE="1", PLUME_BACKUP_RUN_KEY=r"Software\PlumeSuiteTest\Run",
           LOCALAPPDATA=os.path.join(T, "local"), PLUME_SUITE_LANG=os.environ.get("BACKUP_LANG", "en"), PLUME_SUITE_THEME=os.environ.get("BACKUP_THEME", "dark"), PLUME_SUITE_GLASS="0")
p = subprocess.Popen([EXE], env=env)
try:
    for _ in range(300):
        try:
            s = socket.create_connection(("127.0.0.1", PORT), 30)
            break
        except OSError:
            time.sleep(0.1)
    f = s.makefile("rw", encoding="utf-8", newline="\n")

    def cmd(c, **k):
        f.write(json.dumps(dict(k, cmd=c)) + "\n")
        f.flush()
        return json.loads(f.readline())

    def click(i, name="click"):
        time.sleep(0.12)  # the image the click is aimed at
        r = cmd(name, id=i)
        if "error" in r:
            check("a click on " + i, False, r)
        time.sleep(0.12)

    def until(f, what):
        end = time.time() + 15
        while time.time() < end:
            st = cmd("state")
            if f(st):
                return st
            time.sleep(0.05)
        check(what, False, json.dumps(st))
        return st

    def shot(name):
        if os.environ.get("BACKUP_PICS"):
            time.sleep(0.4)
            subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", os.path.join(HERE, "..", "..", "..", "fex", "tests", "ui", "capture.ps1"), "-ProcId", str(p.pid),
                            "-Out", os.path.join(os.environ["BACKUP_PICS"], name + ".png")], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    st = until(lambda s: s["states"][1] == "Away", "the destination that is not there is said")
    check("each plan has its state", st["states"] == ["Never", "Away", "Skipped(1)", "Failed(DestFull)"], st["states"])
    hits = [h["id"] for h in cmd("hits")]
    check("the problems have their remedies", {"Errors(2)", "Retry(1)", "Run(0)", "Open(0)", "Edit(0)"} <= set(hits), hits)
    click("Errors(2)")
    check("the files left out are shown", cmd("state")["errors_open"])
    hits = [h["id"] for h in cmd("hits")]
    check("nothing behind the dialog can be clicked", "Run(0)" not in hits and "ErrorsClose" in hits, hits)
    cmd("keydown", vk=27)
    check("Esc closes it", not cmd("state")["errors_open"])

    # a full destination: its oldest versions go only after a question
    cmd("wheel", x=600, y=400, dy=-30)
    until(lambda s: "Room(3)" in [h["id"] for h in cmd("hits")], "the remedy of a full destination")
    shot("plans")
    held = lambda: sorted(os.listdir(os.path.join(full, "Plume Backup", "Full", "versions")))
    five = held()
    click("Room(3)")
    hits = [h["id"] for h in cmd("hits")]
    check("removing versions is asked first", "RoomYes" in hits and "Run(0)" not in hits, hits)
    shot("room-question")
    click("RoomNo")
    check("no: nothing changes", not cmd("state")["plans"][3]["make_room"] and held() == five)
    click("Room(3)")
    click("RoomYes")
    st = until(lambda s: s["states"][3] == "Fresh", "backed up")
    check("yes: the backup runs again; there is room now, so no version went", st["plans"][3]["make_room"] and len(held()) == 6 and set(five) < set(held()), held())
    click("Edit(3)")
    cmd("wheel", x=600, y=400, dy=-30)
    until(lambda s: "MakeRoom" in [h["id"] for h in cmd("hits")], "the setting")
    shot("editor")
    cmd("keydown", vk=27)
    cmd("wheel", x=600, y=400, dy=30)
    until(lambda s: "Run(0)" in [h["id"] for h in cmd("hits")], "back at the top")

    # two backups
    click("Run(0)")
    cmd("wait", timeout=30)
    st = until(lambda s: s["states"][0] == "Fresh", "backed up")
    check("the first backup is done", st["plans"][0]["last"]["report"]["copied"] == 3, st["plans"][0]["last"])
    time.sleep(1.2)
    put("Work/report.txt", "second, longer")
    os.remove(os.path.join(SRC, "Work", "old draft.txt"))
    put("Work/new.txt", "new")
    click("Run(0)")
    cmd("wait", timeout=30)
    click("Open(0)")
    st = until(lambda s: len(s["restore"]["snaps"]) == 3 and s["restore"]["rows"], "two versions and the removed files")
    kinds = [x["kind"] for x in st["restore"]["snaps"]]
    check("two versions and the removed files", sorted(kinds) == ["Deleted", "Version", "Version"], kinds)
    newest = kinds.index("Version")
    click("Snap(%d)" % newest)

    # what the backup changed
    until(lambda s: s["restore"]["rows"], "its folder")
    click("Changes")
    st = until(lambda s: s["restore"]["list"] and not s["restore"]["list"]["busy"], "what changed")
    got = {os.path.basename(i["rel"]): i["change"] for i in st["restore"]["list"]["items"]}
    check("only what changed is listed", got == {"report.txt": "Changed", "new.txt": "New", "old draft.txt": "Removed"}, got)
    rel = [os.path.basename(i["rel"]) for i in st["restore"]["list"]["items"]]
    click("Row(%d)" % rel.index("old draft.txt"))
    st = until(lambda s: s["restore"]["place"], "the place of the removed file")
    check("the removed file goes back to its place", st["restore"]["place"] == os.path.join(SRC, "Work", "old draft.txt"), st["restore"]["place"])
    click("RestoreHere")
    cmd("wait", timeout=30)
    check("it is back", open(os.path.join(SRC, "Work", "old draft.txt")).read() == "leaves soon")

    # search, then another version of the file
    click("Field(Find)")
    cmd("type", text="report")
    st = until(lambda s: s["restore"]["list"] and s["restore"]["list"]["query"] == "report" and not s["restore"]["list"]["busy"], "search")
    check("the file is found once", [os.path.basename(i["rel"]) for i in st["restore"]["list"]["items"]] == ["report.txt"], st["restore"]["list"])
    cmd("key", vk=13)
    st = until(lambda s: len(s["restore"]["history"]) == 2, "its versions")
    check("Enter takes the first result", st["restore"]["sel"] == 0)
    click("HistOpen")
    check("the versions open as a menu", cmd("state")["menu"] == "History")
    click("Hist(1)")
    st = until(lambda s: s["restore"]["place"] and s["restore"]["from"] != st["restore"]["from"], "the older version")
    put("Work/report.txt", "third, on this PC")
    click("RestoreHere")
    cmd("wait", timeout=30)
    kept = [x for x in os.listdir(os.path.join(SRC, "Work")) if "before restore" in x]
    check("the older version is back, the file that was there is kept", open(report).read() == "first" and len(kept) == 1, kept)

    # double click: the folder that holds the file
    click("Row(0)", "dblclick")
    st = until(lambda s: s["restore"]["list"] is None and s["restore"]["sel"] is not None, "its folder")
    r = st["restore"]
    check("a double click opens its folder with the file chosen", r["path"] == ["Docs", "Work"] and r["rows"][r["sel"]]["name"] == "report.txt", r)
    cmd("keydown", vk=8)
    check("Backspace goes up", cmd("state")["restore"]["path"] == ["Docs"])

    # "Previous versions" of Plume FEx: a file of this PC, sent to the window already open
    click("Nav(Settings)")
    subprocess.run([EXE, "--versions", report], env={k: v for k, v in env.items() if k != "PLUME_BACKUP_TEST_PORT"}, timeout=20)
    st = until(lambda s: s["view"] == "Restore" and s["restore"]["history"], "the versions of a file of this PC")
    r = st["restore"]
    check("the file is shown with its versions", r["path"] == ["Docs", "Work"] and r["rows"][r["sel"]]["name"] == "report.txt", r)

    # the menus answer to the keyboard
    click("Nav(Settings)")
    click("LangOpen")
    cmd("keydown", vk=0x24)
    cmd("keydown", vk=0x28)
    cmd("keydown", vk=0x28)
    cmd("keydown", vk=13)
    st = cmd("state")
    check("a language chosen with the keys", st["settings"]["lang"] == "fr" and st["menu"] is None, st["settings"])
    log = cmd("state")["log"]
    check("nothing failed", not [x for x in log if x.startswith("restore failed")], log)
    cmd("quit")
finally:
    try:
        p.wait(8)
    except subprocess.TimeoutExpired:
        p.kill()  # this TEST instance only
    shutil.rmtree(T, ignore_errors=True)
print(("ALL %d PASS" % n) if not bad else "SOME FAILED")
sys.exit(1 if bad else 0)
