# What a key, a button of the mouse or a closing must not lose or move: the start page's shortcuts, "Don't save" then
# nothing opened, the wheel pressed in the middle of a stroke, cut and paste (the test build has a clipboard of its
# own, in memory), a name still being typed, locked layers, a canvas past the largest one.
#   python apps/create/tests/ui/test_gestures.py <plume-create.exe built with --features test-hook>
import ctypes, json, os, shutil, sys, tempfile, time
from PIL import Image, ImageDraw
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ctl

EXE = sys.argv[1]
TMP = tempfile.mkdtemp(prefix="plume-create-gestures-")
WM_CLOSE = 0x10
fails = 0
post = ctypes.windll.user32.PostMessageW
post.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_size_t, ctypes.c_ssize_t]
DEL, LEFT, RIGHT, ESC = 0x2E, 0x25, 0x27, 0x1B


def check(name, ok, info=""):
    global fails
    fails += not ok
    print(("ok   " if ok else "FAIL ") + name + ("" if ok else f"   {info}"), flush=True)


def app(env=None):
    data = os.path.join(TMP, "data")
    shutil.rmtree(data, ignore_errors=True)
    return ctl.App(EXE, port=48212, data=data, env={"PLUME_SUITE_LANG": "en", **(env or {})})


def kill(a):
    a.p.kill()
    a.p.wait()


def close(a):
    post(a("state")["hwnd"], WM_CLOSE, 0, 0)
    time.sleep(0.5)


def ctrl(a, ch, **kw):
    a("key", vk=ord(ch), ctrl=True, **kw)


def win(a, x, y):
    p = a("doc_to_win", x=x, y=y)
    return {"x": p["x"], "y": p["y"]}


def drag(a, p, q, **kw):
    (p, q) = (win(a, *p), win(a, *q))
    a("drag", x=p["x"], y=p["y"], x2=q["x"], y2=q["y"], **kw)


def select(a, p, q):
    a("click", id="Tool(Select)")
    drag(a, p, q)


def px(a, x, y):
    return a("pixel", x=x, y=y)["rgba"]


photo = os.path.join(TMP, "photo.png")
img = Image.new("RGB", (800, 600), (40, 120, 200))
ImageDraw.Draw(img).rectangle([0, 0, 399, 599], fill=(200, 60, 20))
img.save(photo)
project = os.path.join(TMP, "design.plumecreate")

# --- the document left on the start page is out of reach ---
a = app()
a("open", path=photo)
a("save", path=project)
a("open", path=project)
saved = open(project, "rb").read()
a("key", vk=RIGHT)
ctrl(a, "N")
check("leaving a changed project asks", a("state")["dialog"] == "Unsaved(Home)", a("state")["dialog"])
a("click", id="Act(Discard)")
st = a("state")
check("not saved: the start page", not st["editing"] and not st["dirty"], st)
ctrl(a, "S")
check("Ctrl+S there leaves the file as it was", open(project, "rb").read() == saved and a("state")["toast"] is None, a("state")["toast"])
for k in "ZY":
    ctrl(a, k)
now = a("state")
check("Ctrl+Z and Ctrl+Y change nothing there", (now["ver"], now["history"], now["dirty"]) == (st["ver"], st["history"], False), (now["ver"], now["history"]))
kill(a)
other = os.path.join(TMP, "asked.plumecreate")
a = app({"PLUME_TEST_SAVE": other})
ctrl(a, "S", shift=True)
ctrl(a, "S")
check("nothing to save before anything is opened", not os.path.exists(other))
a("open", path=photo)
a("key", vk=RIGHT)
ctrl(a, "Z")
check("Ctrl+Z still works in the editor", a("state")["layers"][0]["xf"][0] == 400 and a("state")["history"] == [0, 1], a("state")["history"])
ctrl(a, "S")
a.saved()
check("Ctrl+S too", os.path.exists(other) and not a("state")["dirty"])

# --- "Don't save", then nothing opened ---
a("key", vk=RIGHT)
a("keep_copy")
ctrl(a, "O")
check("opening another asks", a("state")["dialog"] == "Unsaved(Open)")
a("click", id="Act(Discard)")
st = a("state")
check("the picker cancelled: still there, still not saved", st["editing"] and st["dirty"] and st["dialog"] is None, st["dirty"])
check("and its copy is kept", any(f.endswith("plumecreate") for f in os.listdir(os.path.join(TMP, "data", "Recovery"))))
kill(a)
bad = os.path.join(TMP, "bad.plumecreate")
open(bad, "w").write("{}")
a = app({"PLUME_TEST_FILES": bad})
a("open", path=photo)
a("key", vk=RIGHT)
ctrl(a, "O")
a("click", id="Act(Discard)")
st = a("state")
check("a project that does not open: the same", st["editing"] and st["dirty"] and st["name"] == "photo", (st["dirty"], st["toast"]))
kill(a)
a = app({"PLUME_TEST_FILES": project})
a("open", path=photo)
a("key", vk=RIGHT)
ctrl(a, "O")
a("click", id="Act(Discard)")
st = a("state")
check("one that opens takes its place", st["name"] == "design" and not st["dirty"], (st["name"], st["dirty"]))
kill(a)

# --- another button in the middle of a gesture ---
a = app()
a("open", path=photo)
before = px(a, 200, 300)
a("slider", sl="BrushSize", value=40)
a("click", id="Tool(Brush)")
a("mouse", down=True, **win(a, 100, 300))
a("move", **win(a, 200, 300))
view = a("state")["view"]
for b in ("Middle", "Right"):
    a("mouse", down=True, button=b, **win(a, 220, 300))
    a("move", **win(a, 240, 300))
    a("mouse", down=False, button=b, **win(a, 240, 300))
a("move", **win(a, 600, 300))
a("mouse", down=False, **win(a, 600, 300))
st = a("state")
check("the stroke goes on under the wheel and the right button", px(a, 200, 300) != before and px(a, 500, 300) != [40, 120, 200, 255], px(a, 500, 300))
check("one step to undo, not saved, the view still", st["history"] == [1, 0] and st["dirty"] and st["view"] == view, (st["history"], st["dirty"]))
ctrl(a, "Z")
check("undone whole", px(a, 200, 300) == before and px(a, 500, 300) == [40, 120, 200, 255])
a("click", id="Tool(Move)")
a("mouse", down=True, **win(a, 400, 300))
a("move", **win(a, 450, 300))
a("mouse", down=True, button="Middle", **win(a, 450, 300))
a("mouse", down=False, button="Middle", **win(a, 450, 300))
a("move", **win(a, 500, 300))
a("mouse", down=False, **win(a, 500, 300))
st = a("state")
check("a move too", st["history"] == [1, 0] and abs(st["layers"][0]["xf"][0] - 500) < 8, (st["history"], st["layers"][0]["xf"]))
ctrl(a, "Z")
a("mouse", down=True, button="Middle", **win(a, 400, 300))
a("move", **win(a, 450, 330))
a("mouse", down=False, button="Middle", **win(a, 450, 330))
check("the wheel alone still moves the view", a("state")["view"][1] != view[1])
moved = a("state")["view"]
a("move", **win(a, 100, 100))
check("and lets it go", a("state")["view"] == moved)
a("click", id="Tool(Brush)")
v = a("state")["history"]
a("mouse", down=True, **win(a, 100, 300))
a("move", **win(a, 300, 300))
a("lost")
a("move", **win(a, 500, 300))
check("the button let go elsewhere: the stroke is taken back, nothing follows the mouse", px(a, 200, 300) == before and px(a, 450, 300) == [40, 120, 200, 255] and a("state")["history"] == v, a("state")["history"])
drag(a, (100, 300), (300, 300))
check("and the next one paints", px(a, 200, 300) != before and a("state")["history"][0] == v[0] + 1, a("state")["history"])
ctrl(a, "Z")
ctrl(a, "0")
a("click", id="Tool(Crop)")
h = a.hit("CropHandle(3)")[0]["rect"]
p = {"x": h[0] + h[2] / 2, "y": h[1] + h[3] / 2}
z = a("state")["view"][0]
a("mouse", down=True, **p)
a("move", x=p["x"] - 100 * z, y=p["y"])
a("mouse", down=True, button="Right", x=p["x"] - 100 * z, y=p["y"])
a("mouse", down=False, button="Right", x=p["x"] - 100 * z, y=p["y"])
a("move", x=p["x"] - 200 * z, y=p["y"])
a("mouse", down=False, x=p["x"] - 200 * z, y=p["y"])
check("a crop frame does not jump", abs(a("state")["crop"][2] - 600) < 1, a("state")["crop"])
a("key", vk=ESC)

# --- cut and paste (in memory) ---
a("click", id="Act(AddText)")
a("type", text="Hello")
st = a("state")
text = st["layers"][-1]["id"]
check("a text is selected", st["sel"] == [text])
ctrl(a, "A")
n = a("state")["history"]
ctrl(a, "X")
st = a("state")
check("Ctrl+X of a part of a text: it stays", len(st["layers"]) == 2 and st["history"] == n and st["toast"] == "Select a photo layer first", (st["toast"], st["history"]))
ctrl(a, "D")
ctrl(a, "V")
check("and nothing was copied", len(a("state")["layers"]) == 2 and a("state")["toast"] == "The clipboard holds no picture", a("state")["toast"])
ctrl(a, "X")
check("without a selection the text is cut", len(a("state")["layers"]) == 1)
ctrl(a, "V")
st = a("state")
check("and comes back as a text", st["layers"][-1]["kind"].get("text") == "Hello", st["layers"][-1])
a("key", vk=DEL)
a("click", id=f"LayerRow({st['layers'][0]['id']})")
select(a, (100, 100), (200, 200))
n = a("state")["history"][0]
ctrl(a, "X")
check("a part of a photo is cut in one step", px(a, 150, 150)[3] == 0 and px(a, 250, 150)[3] == 255 and a("state")["history"][0] == n + 1, (px(a, 150, 150), a("state")["history"]))
ctrl(a, "D")
ctrl(a, "V")
check("and pasted where it was", px(a, 150, 150)[:3] == [200, 60, 20], px(a, 150, 150))
kill(a)
a = app()
a("open", path=photo)
a("place", path=photo)
ids = [l["id"] for l in a("state")["layers"]]
select(a, (100, 100), (200, 200))
a("click", id=f"LayerRow({ids[0]})")
a("click", id=f"LayerRow({ids[1]})", ctrl=True)
st = a("state")
ctrl(a, "X")
check("a part of two photos goes from both, in one step", len(st["sel"]) == 2 and px(a, 150, 150)[3] == 0 and px(a, 250, 150)[3] == 255 and a("state")["history"][0] == st["history"][0] + 1, (st["sel"], px(a, 150, 150), a("state")["history"]))
ctrl(a, "Z")
check("and comes back in one", px(a, 150, 150) == [200, 60, 20, 255], px(a, 150, 150))
kill(a)

# --- a layer copied in a large design, pasted in a small one ---
big = os.path.join(TMP, "big.png")
Image.new("RGB", (4000, 3000), (9, 9, 9)).save(big)
a = app()
a("open", path=big)
a("click", id="Act(AddShape)")
for f, v in ((0, 3400), (1, 2600), (2, 200), (3, 200)):
    a("click", id=f"Field(Geo({f}))")
    a("type", text=str(v))
st = a("state")
check("a shape at the bottom right", st["layers"][-1]["xf"][:4] == [3500, 2700, 200, 200], st["layers"][-1]["xf"])
ctrl(a, "C")
a("preset", key="post")
w, h = a("state")["doc"]
ctrl(a, "V")
st = a("state")
check("it lands in the middle of a smaller canvas", st["layers"][-1]["xf"][:4] == [w / 2, h / 2, 200, 200], (st["doc"], st["layers"][-1]["xf"]))
kill(a)

# --- a picture pasted on the start page is in no file ---
a = app()
a("open", path=photo)
ctrl(a, "C")
ctrl(a, "N")
check("a photo from a file is left without a question", not a("state")["editing"])
ctrl(a, "V")
st = a("state")
check("a pasted picture is a document still to be saved", st["editing"] and st["dirty"], st["dirty"])
close(a)
check("closing asks", a("state")["dialog"] == "Unsaved(Close)", a("state")["dialog"])
a("click", id="Act(CloseDialog)")
a("keep_copy")
check("and a copy is kept", os.listdir(os.path.join(TMP, "data", "Recovery")) != [])
kill(a)

# --- closing with a name or a number still in its box ---
named = os.path.join(TMP, "named.plumecreate")
shutil.copy(project, named)
a = app()
a("open", path=named)
row = f"LayerRow({a('state')['layers'][0]['id']})"
a("click", id=row, clicks=2)
time.sleep(0.3)
check("the name is open", (a("state")["field"] or "").startswith("LayerName"), a("state")["field"])
a("type", text="Sky", enter=False)
close(a)
st = a("state")
check("a name being typed: closing asks", st["dialog"] == "Unsaved(Close)" and st["layers"][0]["name"] == "Sky", (st["dialog"], st["layers"][0]["name"]))
try:
    a("click", id="Act(SaveAndGo)")
except Exception:
    pass
a.p.wait(10)
check("saved with it", '"name":"Sky"' in open(named, encoding="utf-8").read())
a = app()
a("open", path=named)
a("click", id="Field(Geo(0))")
time.sleep(0.3)
a("type", text="25", enter=False)
close(a)
st = a("state")
check("a number being typed: the same", st["dialog"] == "Unsaved(Close)" and st["layers"][0]["xf"][0] == 425, (st["dialog"], st["layers"][0]["xf"]))
kill(a)
a = app()
a("open", path=named)
a("mouse", down=True, **win(a, 400, 300))
a("move", **win(a, 500, 300))
close(a)
st = a("state")
check("a layer still held by the mouse: the same", st["dialog"] == "Unsaved(Close)" and st["dirty"] and st["history"] == [1, 0], (st["dialog"], st["history"]))
kill(a)
for field in (row, "Field(Geo(0))"):
    a = app()
    a("open", path=named)
    a("click", id=field, clicks=2 if field == row else 1)
    time.sleep(0.3)
    f = a("state")["field"]
    try:
        close(a)
    except Exception:
        pass
    try:
        a.p.wait(10)
    except Exception:
        pass
    check(f"a field left as it was ({f}): no question", f is not None and a.p.poll() is not None)
    kill(a)

# --- locked layers keep their place ---
a = app()
a("open", path=photo)
a("click", id="Act(AddShape)")
ids = [l["id"] for l in a("state")["layers"]]
r = a.hit(f"LayerRow({ids[0]})")[0]["rect"]
a("move", x=r[0] + r[2] / 2, y=r[1] + r[3] / 2)
a("click", id=f"LayerLock({ids[0]})")
a("click", id=f"LayerRow({ids[0]})")
st = a("state")
check("the photo is locked and selected", st["sel"] == [ids[0]] and st["layers"][0]["locked"], st["sel"])
n, xf, v = st["history"], st["layers"][0]["xf"], st["ver"]
a("click", id="Act(FlipH)")
a("click", id="Act(Align(Left))")
a("slider", sl="Rotation", value=30)
st = a("state")
check("not turned over, not turned, not aligned, no step", (st["history"], st["layers"][0]["xf"], st["ver"]) == (n, xf, v), (st["history"], st["layers"][0]["xf"]))
kill(a)

# --- past the largest canvas ---
doc = json.load(open(project, encoding="utf-8"))
doc["doc"]["w"], doc["doc"]["h"] = 20000, 600
for l in doc["doc"]["layers"]:
    l["xf"]["cx"] = 10000
wide = os.path.join(TMP, "wide.plumecreate")
json.dump(doc, open(wide, "w", encoding="utf-8"))
a = app()
a("open", path=wide)
st = a("state")
check("a canvas past the largest opens, brought down", st["doc"] == [16000, 600] and st["layers"][0]["xf"][0] == 8000 and st["dirty"], (st["doc"], st["dirty"]))
check("and says so", st["toast"] == "Cropped to 16000 × 600", st["toast"])
a("click", id="Tool(Crop)")
h = a.hit("CropHandle(5)")[0]["rect"]
z = a("state")["view"][0]
p = (h[0] + h[2] / 2, h[1] + h[3] / 2)
a("drag", x=p[0], y=p[1], x2=p[0], y2=p[1] + 30000 * z)
check("a crop frame stops there", a("state")["crop"][3] == 16000, a("state")["crop"])
a("click", id="Act(CropApply)")
again = os.path.join(TMP, "again.plumecreate")
a("save", path=again)
a("open", path=again)
check("cropped so, the project opens again", a("state")["doc"] == [16000, 16000] and a("state")["name"] == "again", a("state")["toast"])
kill(a)

# --- blur and sharpening together ---
a = app()
a("open", path=photo)
a("slider", sl="Adj(11)", value=20)
a("slider", sl="Adj(10)", value=80)
a("repaint")
time.sleep(0.5)
check("a layer blurred and sharpened is drawn", a.p.poll() is None and a("state")["history"][0] == 2)
kill(a)
shutil.rmtree(TMP, ignore_errors=True)
print("failures:", fails)
sys.exit(1 if fails else 0)
