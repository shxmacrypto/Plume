# Drives the window of Plume Clean through its test hook, in a sandbox folder: nothing outside it can be removed, the
# real Recycle Bin, mouse, keyboard and settings are not touched.
#   cargo build --profile fast -p plume-clean --features test-hook
#   python apps/clean/tests/ui/run.py [program] [folder for the pictures]
import ctypes, json, os, shutil, socket, subprocess, sys, tempfile, time
from ctypes import wintypes

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", "..", ".."))
EXE = sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "target", "fast", "plume-clean.exe")
PORT = int(os.environ.get("CLEAN_PORT") or 47741)
T = tempfile.mkdtemp(prefix="plume-clean-ui-")
PICS = sys.argv[2] if len(sys.argv) > 2 else os.path.join(T, "pictures")
BOX, DATA = os.path.join(T, "box"), os.path.join(T, "data")
os.makedirs(PICS, exist_ok=True)
bad, n = [], 0


def check(what, ok, more=""):
    global n
    n += 1
    print(("PASS " if ok else "FAIL ") + what + ("" if ok else "   " + str(more)[:700]))
    if not ok:
        bad.append(what)


def put_there(path, t):
    """The date a file was created, or put where it is (`os.utime` only sets when it was written)."""
    k = ctypes.WinDLL("kernel32")
    k.CreateFileW.restype = wintypes.HANDLE
    h = wintypes.HANDLE(k.CreateFileW(path, 0x100, 7, None, 3, 0, None))
    ticks = int((t + 11644473600) * 10_000_000)
    k.SetFileTime(h, ctypes.byref(wintypes.FILETIME(ticks & 0xFFFFFFFF, ticks >> 32)), None, None)
    k.CloseHandle(h)


def put(rel, size, days=0, fill=None):
    p = os.path.normpath(os.path.join(BOX, rel))
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p, "wb") as f:
        f.write((fill or b"x") * size)
    if days:
        t = time.time() - days * 86400
        os.utime(p, (t, t))
        put_there(p, t)
    return p


for rel, size in (("Files/Films/holiday.mp4", 9_000_000), ("Files/Films/old.mp4", 5_000_000), ("Files/Work/report.docx", 400_000), ("Files/Work/copy/report.docx", 400_000), ("Files/music.flac", 3_000_000), ("Windows/System32/a.dll", 700_000), ("LocalAppData/Game/cache.bin", 600_000)):
    put(rel, size)
put("LocalAppData/Temp/fresh.tmp", 1000)
os.makedirs(os.path.join(BOX, "Downloads"))
os.makedirs(os.path.join(BOX, "RecycleBin"))
os.makedirs(DATA)


def run(lang, theme, body):
    json.dump({"lang": lang, "theme": theme, "dup_mb": 1}, open(os.path.join(DATA, "settings.json"), "w"))
    env = {k: v for k, v in os.environ.items() if not k.startswith("PLUME_")}
    env.update(PLUME_CLEAN_SANDBOX=BOX, PLUME_CLEAN_DIR=DATA, PLUME_CLEAN_TEST_PORT=str(PORT), PLUME_CLEAN_NOACTIVATE="1", PLUME_SUITE_GLASS="0")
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

        def until(f, what, seconds=20):
            end = time.time() + seconds
            while True:
                st = cmd("state")
                if f(st):
                    return st
                if time.time() > end:
                    check(what, False, json.dumps({k: v for k, v in st.items() if k not in ("suggestions", "drives")}))
                    return st
                time.sleep(0.05)

        def shot(name):
            time.sleep(0.4)
            picture = os.path.join(PICS, name + ".bmp")
            cmd("shot", file=picture)
            end = time.time() + 5
            while not os.path.exists(picture) and time.time() < end:
                time.sleep(0.05)

        body(cmd, until, shot)
    finally:
        p.kill()  # this TEST instance only
        p.wait(10)


def main(cmd, until, shot):
    def rows():
        return [r["name"] for r in cmd("state")["rows"]]

    def bin_of(name):
        # the menu of a row, then its last line
        cmd("rclick", id="Row(%d)" % rows().index(name))
        time.sleep(0.1)
        items = cmd("state")["menu"]
        check("the menu of %s offers the Recycle Bin last" % name, items and items[-1] == "Send to the Recycle Bin…", items)
        cmd("click", id="MenuItem(%d)" % (len(items) - 1))

    cmd("scan", path=os.path.join(BOX, "Files", "Films"))
    st = until(lambda s: s["tree"] and not s["scanning"], "scanned")
    check("the map holds the two films", rows() == ["holiday.mp4", "old.mp4"], rows())
    old = os.path.join(BOX, "Files", "Films", "old.mp4")
    bin_of("old.mp4")
    st = until(lambda s: s["modal"], "the question")
    check("it asks first, with what it is", "old.mp4" in st["modal"] and "5000000" in st["modal"] and os.path.isfile(old), st["modal"])
    shot("bin-question")
    cmd("click", id="ModalCancel")
    check("Cancel: the file stays", os.path.isfile(old) and not cmd("state")["modal"])
    # by the Del key, on the row chosen
    cmd("click", id="Row(1)")
    cmd("key", vk=0x2E)
    until(lambda s: s["modal"], "the question by Del")
    cmd("click", id="ModalOk")
    st = until(lambda s: not s["binning"], "removed")
    check("OK: the file goes, the other stays", not os.path.exists(old) and os.path.isfile(old.replace("old", "holiday")), st["toast"])
    check("the map follows without a new scan", rows() == ["holiday.mp4"] and st["tree"]["size"] == 9_000_000 and st["tree"]["files"] == 1, st["tree"])
    check("and it says so", st["toast"] == "“old.mp4” is in the Recycle Bin.", st["toast"])
    shot("bin-done")
    # one that is in use
    held = subprocess.Popen([sys.executable, "-c", "import sys,time,ctypes;h=ctypes.windll.kernel32.CreateFileW(sys.argv[1],0x80000000,1,None,3,0,None);print('ok',flush=True);time.sleep(60)", os.path.join(BOX, "Files", "Films", "holiday.mp4")], stdout=subprocess.PIPE)
    held.stdout.readline()
    cmd("click", id="Row(0)")
    cmd("key", vk=0x2E)
    until(lambda s: s["modal"], "the question")
    cmd("click", id="ModalOk")
    st = until(lambda s: not s["binning"] and s["toast"], "refused")
    held.kill()
    check("a file in use stays, on the disk and in the map", os.path.isfile(old.replace("old", "holiday")) and rows() == ["holiday.mp4"], st["toast"])

    # Windows' own files
    cmd("scan", path=os.path.join(BOX, "Windows"))
    until(lambda s: s["tree"] and not s["scanning"] and s["tree"]["root"].endswith("Windows"), "scanned")
    cmd("click", id="Row(0)")
    cmd("key", vk=0x2E)
    time.sleep(0.5)
    st = cmd("state")
    check("Windows' files are refused without a question", not st["modal"] and st["toast"].startswith("Windows, a program"), (st["modal"], st["toast"]))

    # a setting changed while it measures is followed
    cmd("scan", path=os.path.join(BOX, "Files"))
    until(lambda s: s["tree"] and not s["scanning"] and s["tree"]["root"].endswith("Files"), "scanned")
    cmd("go", view="cleanup")
    cmd("go", view="settings")
    cmd("click", id='Choice("large_mb", 0)')
    cmd("go", view="cleanup")
    until(lambda s: not s["measuring"] and s["suggestions"], "measured")
    st = cmd("state")
    measured = [l for l in st["log"] if l.startswith("measured")]
    check("measured again after the change", len(measured) >= 2 and st["settings"]["large_mb"] == 100, measured)
    temp = [s for s in st["suggestions"] if s["kind"] == "temp"][0]
    check("a temporary file of today is not offered", temp["count"] == 0, temp)
    # duplicates: a scan that ends meanwhile makes them out of date
    cmd("click", id="FindDupes")
    cmd("scan", path=os.path.join(BOX, "Files", "Films"))
    until(lambda s: not s["scanning"] and s["tree"], "scanned")
    time.sleep(1)
    st = cmd("state")
    check("duplicates of another scan are not shown", st["dups"] == "NotYet", st["dups"])
    check("the PC may sleep again", st["awake"] == 0, st["awake"])


def questions(cmd, until, shot):
    """A question, a menu and the list being looked at, when a new scan or a new measure comes."""
    three = [put("Files/Again/%s.bin" % n, size) for n, size in (("one", 3000), ("two", 2000), ("three", 1000))]
    here = os.path.dirname(three[0])

    def rows():
        return [r["name"] for r in cmd("state")["rows"]]

    def scans():
        return sum(l.startswith("scan ") for l in cmd("state")["log"])

    cmd("scan", path=here)
    until(lambda s: s["tree"] and not s["scanning"], "scanned")
    cmd("click", id="Row(2)")
    cmd("key", vk=0x2E)
    until(lambda s: s["modal"], "the question")
    was = scans()
    for vk, ctrl in ((0x74, False), (0x33, True), (0xBC, True)):
        cmd("key", vk=vk, ctrl=ctrl)
    st = cmd("state")
    check("a question open: F5 and the pages wait for the answer", st["modal"] and st["view"] == "Map" and scans() == was, (st["modal"], st["view"], scans()))
    # (a scan asked from elsewhere)
    cmd("scan", path=here)
    st = until(lambda s: s["tree"] and not s["scanning"], "scanned again")
    check("a new scan closes the question", not st["modal"], st["modal"])
    cmd("key", vk=0x1B)
    check("nothing was sent, the map is whole", all(map(os.path.isfile, three)) and rows() == ["one.bin", "two.bin", "three.bin"], rows())
    cmd("rclick", id="Row(1)")
    check("a menu is open", cmd("state")["menu"])
    cmd("key", vk=0x74)
    st = until(lambda s: s["tree"] and not s["scanning"], "scanned by F5")
    check("F5 closes the menu and scans", not st["menu"] and scans() == was + 2, (st["menu"], scans()))

    # the cleanup: the list looked at is followed, the Recycle Bin goes first
    temp, old = put("LocalAppData/Temp/old.tmp", 5000, 5), put("Downloads/setup.exe", 7000, 200)
    copied = put("Downloads/copied.exe", 6000)
    os.utime(copied, (time.time() - 200 * 86400,) * 2)
    deleted = put("RecycleBin/deleted.txt", 300)

    def place(kind):
        return [s["kind"] for s in cmd("state")["suggestions"]].index(kind)

    def measured():
        return sum(l.startswith("measured") for l in cmd("state")["log"])

    cmd("go", view="cleanup")
    until(lambda s: not s["measuring"] and s["suggestions"], "measured")
    cmd("click", id="Refresh")
    st = until(lambda s: not s["measuring"], "measured")
    downloads = [s for s in st["suggestions"] if s["kind"] == "old_downloads"][0]
    check("a file copied today is no old download", [os.path.basename(i["path"]) for i in downloads["items"]] == ["setup.exe"], downloads)
    before = place("old_downloads")
    cmd("click", id="Review(%d)" % before)
    os.remove(temp)
    n0 = measured()
    cmd("key", vk=0x74)
    st = until(lambda s: not s["measuring"] and measured() > n0, "measured again")
    check("the list looked at is still the same", st["review"] == place("old_downloads") == before - 1, (before, st["review"], place("old_downloads")))
    shot("review-after-a-measure")
    cmd("click", id="ReviewAll(true)")
    cmd("click", id="ReviewDone")
    put("LocalAppData/Temp/old.tmp", 5000, 5)
    n0 = measured()
    cmd("key", vk=0x74)
    until(lambda s: not s["measuring"] and measured() > n0, "measured with a temporary file")
    for kind in ("temp", "recycle_bin"):
        if not [s for s in cmd("state")["suggestions"] if s["kind"] == kind][0]["selected"]:
            cmd("click", id="Tick(%d)" % place(kind))
    cmd("click", id="Clean")
    until(lambda s: s["modal"], "Clean now?")
    shot("clean-now")
    cmd("key", vk=0x0D)
    st = until(lambda s: s["result"] and not s["cleaning"] and not s["measuring"], "cleaned")
    order = [l for l in st["log"] if l.startswith("clean ")][-1]
    check("the Recycle Bin is emptied before anything is sent there", order.startswith("clean recycle_bin,") and "temp" in order, order)
    check("what was ticked is gone, the rest stays", not any(map(os.path.exists, (temp, old, deleted))) and os.path.isfile(copied), st["result"])


def picture(name):
    def body(cmd, until, shot):
        cmd("scan", path=os.path.join(BOX, "LocalAppData", "Game"))
        until(lambda s: s["tree"] and not s["scanning"], "scanned")
        cmd("click", id="Row(0)")
        cmd("key", vk=0x2E)
        until(lambda s: s["modal"], "the question")
        shot(name)

    return body


try:
    run("en", "dark", main)
    run("en", "dark", questions)
    run("de", "light", picture("bin-question-de-light"))
    run("pl", "dark", picture("bin-question-pl-dark"))
finally:
    shutil.rmtree(T, ignore_errors=True)
print(("ALL %d PASS" % n) if not bad else "SOME FAILED")
sys.exit(1 if bad else 0)
