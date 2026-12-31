# What is not saved is not lost: the copy kept while changes are not saved, its offer at the next start, the question
# when Windows signs out; and what the keyboard may not do in the middle of a gesture.
#   python apps/create/tests/ui/test_recovery.py <plume-create.exe built with --features test-hook>
import ctypes, os, shutil, sys, tempfile, time
from PIL import Image
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ctl

EXE = sys.argv[1]
TMP = os.path.join(tempfile.gettempdir(), "plume-next", "create")
DATA = os.path.join(TMP, "recovery-data")
KEPT = os.path.join(DATA, "Recovery")
fails = 0

WM_QUERYENDSESSION, WM_ENDSESSION = 0x11, 0x16
send = ctypes.windll.user32.SendMessageW
send.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_size_t, ctypes.c_ssize_t]
send.restype = ctypes.c_ssize_t


def check(name, ok, info=""):
    global fails
    fails += not ok
    print(("ok   " if ok else "FAIL ") + name + ("" if ok else f"   {info}"), flush=True)


def app(env=None):
    return ctl.App(EXE, port=48211, data=DATA, env=env)


def kill(a):
    a.p.kill()
    a.p.wait()


def kept():
    return sorted(f for f in os.listdir(KEPT)) if os.path.isdir(KEPT) else []


shutil.rmtree(DATA, ignore_errors=True)
os.makedirs(DATA)
photo = os.path.join(TMP, "photo.png")
Image.new("RGB", (800, 600), (40, 120, 200)).save(photo)
project = os.path.join(TMP, "My design.plumecreate")

# --- the app stops with changes not saved ---
a = app()
check("a first start offers nothing", a("state")["dialog"] is None and not a("state")["kept"])
a("open", path=photo)
a("keep_copy")
check("no copy without a change", kept() == [], kept())
a("key", vk=0x27)
check("a move is a change", a("state")["dirty"])
a("keep_copy")
check("a copy is kept", len(kept()) == 2, kept())
check("the copy is said to be the one of the photo", "photo" in open(os.path.join(KEPT, [k for k in kept() if k.endswith("json")][0]), encoding="utf-8").read())
xf = a("state")["layers"][0]["xf"]
kill(a)

a = app()
st = a("state")
check("the next start offers it", st["dialog"] == "Recover(0)" and st["kept"] == ["photo"], (st["dialog"], st["kept"]))
a.shot("recovery-offer-light" if len(sys.argv) < 3 else "recovery-offer")
a("click", id="Act(CloseDialog)")
st = a("state")
check("later: it stays on the start page", st["dialog"] is None and st["kept"] == ["photo"] and len(kept()) == 2)
a.shot("recovery-start-page")
a("click", id="Kept(0)")
a("click", id="Act(CopyOpen)")
st = a("state")
check("opened as it was, still to be saved", st["editing"] and st["dirty"] and st["name"] == "photo" and st["layers"][0]["xf"] == xf, st)
check("its copy is still there while it is not saved", len(kept()) == 2, kept())
kill(a)

# --- saved: the copy goes ---
a = app(env={"PLUME_TEST_SAVE": project})
a("click", id="Act(CopyOpen)")
a("key", vk=0x53, ctrl=True)
a.saved()
st = a("state")
check("saved", os.path.isfile(project) and not st["dirty"], st["toast"])
check("the copy is gone once saved", kept() == [], kept())
a("key", vk=0x27)
a("keep_copy")
kill(a)
a = app()
a("click", id="Act(CopyOpen)")
st = a("state")
check("a copy of a project saves to the project", st["path"] == project, st["path"])
kill(a)
os.utime(project, (time.time() + 60, time.time() + 60))
a = app(env={"PLUME_SUITE_LANG": "de", "PLUME_SUITE_THEME": "light"})
a.shot("recovery-offer-light-german")
a("click", id="Act(CopyOpen)")
check("not when the project was changed since", a("state")["path"] is None, a("state")["path"])
kill(a)

# --- deleted ---
a = app()
a("click", id="Act(CopyDelete)")
st = a("state")
check("deleted when asked", st["dialog"] is None and not st["kept"] and kept() == [], (st["kept"], kept()))

# --- Windows signs out (only this window hears it) ---
hwnd = a("state")["hwnd"]
check("nothing to save: Windows goes on", send(hwnd, WM_QUERYENDSESSION, 0, 0) == 1)
a("open", path=photo)
a("key", vk=0x27)
check("changes not saved: Windows waits", send(hwnd, WM_QUERYENDSESSION, 0, 0) == 0)
st = a("state")
check("the question is asked", st["dialog"] == "Unsaved(Close)", st["dialog"])
send(hwnd, WM_ENDSESSION, 1, 0)
check("a copy is kept in case it stops all the same", len(kept()) == 2, kept())
a.shot("recovery-sign-out")
a("click", id="Act(CloseDialog)")
check("staying keeps the design", a("state")["dirty"] and a("state")["dialog"] is None)
send(hwnd, WM_QUERYENDSESSION, 0, 0)
try:
    a("click", id="Act(Discard)")
except Exception:
    pass
for _ in range(50):
    if a.p.poll() is not None:
        break
    time.sleep(0.1)
check("don't save: it closes and keeps nothing", a.p.poll() is not None and kept() == [], (a.p.poll(), kept()))

# --- the keyboard in the middle of a gesture, and steps that change nothing ---
a = app()
a("open", path=photo)
st = a("state")
c = a("doc_to_win", x=400, y=300)
d = a("doc_to_win", x=500, y=300)
a("click", id="Tool(Select)")
p0, p1 = a("doc_to_win", x=100, y=100), a("doc_to_win", x=300, y=300)
a("drag", x=p0["x"], y=p0["y"], x2=p1["x"], y2=p1["y"])
check("a selection", a("state")["selection"] is not None)
a("click", id="Tool(Move)")
a("drag", x=c["x"], y=c["y"], x2=d["x"], y2=d["y"], esc=True)
st = a("state")
check("Esc takes back the move, not the selection", st["selection"] is not None and st["layers"][0]["xf"][0] == 400 and not st["dirty"], (st["selection"], st["layers"][0]["xf"]))
a("drag", x=c["x"], y=c["y"], x2=d["x"], y2=d["y"], key=0x2E)
st = a("state")
check("Delete during a move does nothing", len(st["layers"]) == 1 and abs(st["layers"][0]["xf"][0] - 500) < 3 and st["history"][0] == 1, (st["layers"], st["history"]))
a("key", vk=0x5A, ctrl=True)
row = a.hit("LayerRow(")[0]["rect"]
a("move", x=row[0] + row[2] / 2, y=row[1] + row[3] / 2)  # (the lock shows under the pointer)
h = a.hit("LayerLock(")[0]["id"]
a("click", id=h)
n = a("state")["history"]
a("key", vk=0x27)
check("moving a locked layer is not a step to undo", a("state")["history"] == n, (n, a("state")["history"]))
before = a("pixel", x=200, y=200)["rgba"]
a("key", vk=0x2E)
check("Delete leaves the pixels of a locked photo", a("pixel", x=200, y=200)["rgba"] == before == [40, 120, 200, 255], before)
a("click", id="Act(RemoveBg)")
st = a("state")
check("a plain photo keeps its picture", not st["layers"][0]["mask"], st["toast"])
kill(a)
shutil.rmtree(TMP, ignore_errors=True)
print("failures:", fails)
sys.exit(1 if fails else 0)
