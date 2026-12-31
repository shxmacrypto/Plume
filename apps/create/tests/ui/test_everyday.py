# What one does every day with Plume Create, step by step: photos stay sharp wherever they are put, the crop frame keeps the shape chosen, several files
# picked at once, the background of a new design recoloured, a long press on an arrow, a value looked at and left as it was, a large photo saved.
#   python test_everyday.py <plume-create.exe built with --features test-hook>
import ctypes, os, random, shutil, sys, tempfile, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from ctl import App
from PIL import Image

EXE = sys.argv[1]
TMP = tempfile.mkdtemp(prefix="plume-create-everyday-")
LEFT, RIGHT, ESC = 0x25, 0x27, 0x1B
fails, passes, apps = [], 0, []


def check(name, ok, info=""):
    global passes
    if ok:
        passes += 1
        print("  ok  ", name)
    else:
        fails.append(name)
        print("  FAIL", name, info)


def app(env=None):
    a = App(EXE, port=48213, data=os.path.join(TMP, "data"), env={"PLUME_SUITE_THEME": "dark", "PLUME_SUITE_LANG": "en", **(env or {})})
    apps.append(a)
    time.sleep(0.8)
    return a


def quit(a):
    a.close()
    a.p.wait(10)


def ctrl(a, k, **kw):
    a("key", vk=ord(k), ctrl=True, **kw)


def win(a, x, y):
    p = a("doc_to_win", x=x, y=y)
    return {"x": p["x"], "y": p["y"]}


def drag(a, p, q, **kw):
    p, q = win(a, *p), win(a, *q)
    a("drag", x=p["x"], y=p["y"], x2=q["x"], y2=q["y"], **kw)


def corner(l):
    x, y, w, h, _ = l["xf"]
    return x - w / 2, y - h / 2


def whole(l):
    return all(abs(v - round(v)) < 1e-3 for v in corner(l))


def same_pixels(a, l, img, name):
    """The photo of layer l, in the exported picture, pixel for pixel."""
    out = a("export", path=os.path.join(TMP, name + ".png"))["path"]
    x, y = (round(v) for v in corner(l))
    got = Image.open(out).convert("RGB")
    box = (max(x, 0), max(y, 0), min(x + img.width, got.width), min(y + img.height, got.height))
    return got.crop(box).tobytes() == img.crop((box[0] - x, box[1] - y, box[2] - x, box[3] - y)).tobytes()


random.seed(5)
grain = Image.frombytes("RGB", (501, 301), random.randbytes(501 * 301 * 3))
photo = os.path.join(TMP, "grain.png")
grain.save(photo)
second = os.path.join(TMP, "second.png")
Image.new("RGB", (640, 480), (30, 160, 90)).save(second)

try:
    # --- a photo stays sharp wherever it is put ---
    a = app()
    a("preset", key="post")
    a("place", path=photo)
    l = a("state")["layers"][-1]
    check("placed on a whole pixel", whole(l), l["xf"])
    check("placed: its own pixels", same_pixels(a, l, grain, "placed"))
    for k, (dx, dy) in enumerate([(101.3, 57.7), (-233.4, 90.2), (12.9, -160.6)]):
        c = a("state")["layers"][-1]["xf"]
        drag(a, (c[0], c[1]), (c[0] + dx, c[1] + dy), alt=True)
        l = a("state")["layers"][-1]
        check(f"moved by hand, {k + 1}: on a whole pixel", whole(l) and abs(l["xf"][0] - c[0] - dx) < 1.5, l["xf"])
    check("moved: its own pixels", same_pixels(a, l, grain, "moved"))
    for to in ("HCenter", "VCenter"):
        a("click", id=f"Act(Align({to}))")
    l = a("state")["layers"][-1]
    check("centred: its own pixels", same_pixels(a, l, grain, "centred") and abs(l["xf"][0] - 540) < 1 and abs(l["xf"][1] - 540) < 1, l["xf"])

    # --- a group goes up to the edge ---
    a("click", id="Act(Duplicate)")
    ids = [x["id"] for x in a("state")["layers"][1:]]
    a("click", id=f"LayerRow({ids[0]})")
    a("click", id=f"LayerRow({ids[1]})", ctrl=True)
    ctrl(a, "G")
    a("click", id="Act(Align(Left))")
    a("click", id="Act(Align(Top))")
    l = min((x for x in a("state")["layers"] if "image" in x["kind"]), key=lambda x: corner(x))
    check("a group lined up on the left and the top: no gap", corner(l) == (0, 0), corner(l))
    quit(a)

    # --- the crop frame ---
    a = app()
    a("open", path=second)
    a("click", id="Tool(Crop)")
    seg = lambda i: a("click", id=f"Seg(CropRatio, {i})")
    size = lambda: [round(v, 1) for v in a("state")["crop"][2:4]]
    seg(4)
    tall = size()
    check("9:16 takes the whole height", tall == [270, 480], tall)
    seg(5)
    check("then 16:9 the whole width", size() == [640, 360], size())
    seg(4)
    check("and back: as before", size() == tall, size())
    seg(2)
    a("slider", sl="Straighten", value=10)
    w, h = size()
    check("straightened, a square stays a square", abs(w - h) < 0.5 and w > 300, (w, h))
    a("slider", sl="Straighten", value=0)
    check("and grows back", size() == [480, 480], size())
    seg(0)
    check("free: the whole picture again", size() == [640, 480], size())
    h3 = a.hit("CropHandle(3)")[0]["rect"]
    z = a("state")["view"][0]
    p = (h3[0] + h3[2] / 2, h3[1] + h3[3] / 2)
    a("drag", x=p[0], y=p[1], x2=p[0] - 200 * z, y2=p[1])
    seg(2)
    c = a("state")["crop"]
    check("a frame made by hand: the square is taken in it", abs(c[2] - 440) < 1 and abs(c[0] - 220) < 1, c)
    seg(0)
    check("free again: the frame made by hand", abs(size()[0] - 440) < 1 and size()[1] == 480, size())
    seg(2)
    a("key", vk=0x0D)
    check("cropped", a("state")["doc"] == [440, 440], a("state")["doc"])
    a("click", id="Tool(Crop)")
    ctrl(a, "Z")
    st = a("state")
    check("undone while cropping: the frame is that of the picture", st["doc"] == [640, 480] and (st["crop"] is None or st["crop"][:4] == [320, 240, 640, 480]), (st["doc"], st["crop"]))
    a("click", id="Tool(Move)")
    a("click", id="Tool(Crop)")
    a("open", path=photo)
    st = a("state")
    check("another photo while the crop tool is on: a frame, or another tool", st["tool"] != "Crop" or st["crop"] is not None, (st["tool"], st["crop"]))
    a("click", id="Tool(Move)")
    ctrl(a, "A")
    a("click", id="Tool(Select)")
    quit(a)

    # --- several files picked at once ---
    a = app({"PLUME_TEST_FILES": photo + ";" + second})
    a("preset", key="post")
    a("click", id="Act(Place)")
    st = a("state")
    check("two photos picked: both are there, one step", [x["name"] for x in st["layers"]][1:] == ["grain", "second"] and st["history"][0] == 1, ([x["name"] for x in st["layers"]], st["history"]))
    quit(a)

    # --- a new design ---
    a = app()
    a("preset", key="post")
    a("click", id="Tool(Fill)")
    drag(a, (500, 500), (500, 500), steps=1)
    st = a("state")
    check("the fill tool recolours the background of a new design", a("pixel", x=500, y=500)["rgba"][:3] == [0xDB, 0x2B, 0x9A] and st["history"] == [1, 0], (a("pixel", x=500, y=500), st["history"]))
    ctrl(a, "Z")

    # --- an arrow held down is one step ---
    a("click", id="Tool(Move)")
    a("place", path=photo)
    a("slider", sl="Opacity", value=40.4)
    st = a("state")
    x0, n0 = st["layers"][-1]["xf"][0], st["history"][0]
    for _ in range(100):
        a.f.write('{"cmd":"key","vk":%d}\n' % RIGHT); a.f.flush(); a.f.readline()
    st = a("state")
    check("an arrow held down moves", st["layers"][-1]["xf"][0] == x0 + 100, st["layers"][-1]["xf"])
    check("and is one step", st["history"][0] == n0 + 1, (n0, st["history"]))
    ctrl(a, "Z")
    check("undone at once", a("state")["layers"][-1]["xf"][0] == x0, a("state")["layers"][-1]["xf"])
    a("key", vk=RIGHT)
    time.sleep(1.3)
    a("key", vk=RIGHT)
    check("two presses apart are two steps", a("state")["history"][0] == n0 + 2, a("state")["history"])
    a("key", vk=RIGHT)
    ctrl(a, "Z")
    a("key", vk=LEFT)
    check("after an undo, a step of its own", a("state")["history"] == [n0 + 2, 0], a("state")["history"])

    # --- a value looked at and left as it was ---
    st = a("state")
    was = st["layers"][-1]["opacity"]
    a("click", id="Field(Value(Opacity))")
    check("the field is open", a("state")["field"] == "Value(Opacity)", a("state")["field"])
    a("click", id="Tool(Hand)")
    now = a("state")
    check("left as it was: nothing changed", now["layers"][-1]["opacity"] == was and now["history"] == st["history"], (was, now["layers"][-1]["opacity"], now["history"]))

    # --- a mask replaced by the selection is one step ---
    a("click", id="Tool(Select)")
    a("click", id="Act(MaskAdd)")
    n = a("state")["history"][0]
    check("a mask is there", a("state")["layers"][-1]["mask"] is True, a("state")["layers"][-1])
    drag(a, (400, 400), (600, 600))
    a("click", id="Act(SelToMask)")
    st = a("state")
    check("the selection takes its place", st["layers"][-1]["mask"] is True and st["history"][0] == n + 1, (st["layers"][-1]["mask"], st["history"]))
    ctrl(a, "Z")
    check("one step back: the mask as before", a("state")["layers"][-1]["mask"] is True, a("state")["layers"][-1]["mask"])
    quit(a)

    # --- the whole picture turned ---
    def exported(name):
        return Image.open(a("export", path=os.path.join(TMP, name + ".png"))["path"]).convert("RGB")

    def is_grain(img, turns):
        want = grain if turns is None else grain.transpose(turns)
        return img.size == want.size and img.tobytes() == want.tobytes()

    R = ord("R")
    a = app()
    a("open", path=photo)
    a("key", vk=R)
    st = a("state")
    check("R: turned to the right, one step", st["doc"] == [301, 501] and st["history"] == [1, 0], (st["doc"], st["history"]))
    check("every pixel in its place", is_grain(exported("right"), Image.Transpose.ROTATE_270))
    a("save", path=os.path.join(TMP, "turned.plumecreate"))
    a("key", vk=R, shift=True)
    check("Shift+R: back as it was", a("state")["doc"] == [501, 301] and is_grain(exported("back"), None))
    a("key", vk=R, shift=True)
    check("Shift+R: turned to the left", is_grain(exported("left"), Image.Transpose.ROTATE_90))
    for _ in range(3):
        ctrl(a, "Z")
    check("undone, three steps", a("state")["doc"] == [501, 301] and a("state")["history"] == [0, 3] and is_grain(exported("undone"), None), a("state")["history"])
    a("click", id="Tool(Crop)")
    a("click", id="Act(Turn(true))")
    st = a("state")
    check("turned from the crop bar: the frame with it", st["doc"] == [301, 501] and st["crop"][2:4] == [301, 501] and st["tool"] == "Crop", (st["doc"], st["crop"], st["tool"]))
    a("click", id="Seg(CropRatio, 4)")
    a("slider", sl="Straighten", value=6)
    before = a("state")["crop"]
    a("key", vk=R)
    after = a("state")["crop"]
    check("a 9:16 frame becomes a 16:9 one, as straight", abs(after[2] - before[3]) < 0.1 and abs(after[3] - before[2]) < 0.1 and after[4] == before[4], (before, after))
    a("key", vk=0x0D)
    w, h = a("state")["doc"]
    check("and is cropped so", abs(w / h - 16 / 9) < 0.02, (w, h))
    out = Image.open(a("export", path=os.path.join(TMP, "corners.png"))["path"]).convert("RGBA")
    check("no empty corner", min(out.getpixel(p)[3] for p in ((1, 1), (w - 2, 1), (1, h - 2), (w - 2, h - 2))) == 255)
    a("open", path=os.path.join(TMP, "turned.plumecreate"))
    check("saved turned, opened turned", a("state")["doc"] == [301, 501] and is_grain(exported("again"), Image.Transpose.ROTATE_270))
    a("click", id="AppMenu")
    check("in the menu too", len(a.hit("MenuItem")) > 8)
    quit(a)

    # --- a large project is saved away from the window ---
    big, project = os.path.join(TMP, "big.png"), os.path.join(TMP, "big.plumecreate")
    noise = Image.frombytes("RGB", (1250, 875), random.randbytes(1250 * 875 * 3)).resize((5000, 3500), Image.Resampling.BICUBIC)
    noise.save(big, compress_level=1)

    def saved():
        for _ in range(600):
            if not a("state").get("saving"):
                return True
            time.sleep(0.05)
        return False

    a = app({"PLUME_TEST_SAVE": project})
    a("open", path=big)
    a("key", vk=R)
    t = time.time()
    ctrl(a, "S")
    t = time.time() - t
    st = a("state")
    check("Ctrl+S on 17 megapixels: the window answers at once", t < 0.8, f"{t:.1f} s")
    check("and says that it is saving", st.get("saving") and st["toast"] == "Saving…" and st["dirty"], (st.get("saving"), st["toast"], st["dirty"]))
    check("then that it is saved", saved() and a("state")["toast"] == "Project saved" and a("state")["dirty"] is False and a("state")["name"] == "big", a("state")["toast"])
    a("key", vk=RIGHT)
    ctrl(a, "S")
    a("key", vk=RIGHT)
    saved()
    st = a("state")
    check("changed while it was saved: still to be saved", st["dirty"] is True and st["toast"] == "Project saved", (st["dirty"], st["toast"]))
    a("click", id="Act(Home)")
    check("the start page asks", "Unsaved" in (a("state")["dialog"] or ""), a("state")["dialog"])
    a("click", id="Act(SaveAndGo)")
    st = a("state")
    check("Save: the question goes, the design stays while it is written", st["dialog"] is None and st["editing"], (st["dialog"], st["editing"]))
    check("then the start page", saved() and not a("state")["editing"], a("state")["editing"])
    a("open", path=project)
    st = a("state")
    check("all of it is in the project", st["doc"] == [3500, 5000] and st["layers"][-1]["xf"][0] == 1752 and not st["dirty"], (st["doc"], st["layers"][-1]["xf"]))
    a("key", vk=RIGHT)
    ctrl(a, "S")
    a("click", id="Act(Home)")
    st = a("state")
    check("the start page at once after Ctrl+S: saved, no question", not st["editing"] and st["dialog"] is None, (st["editing"], st["dialog"]))
    a("open", path=project)
    check("with the last change", a("state")["layers"][-1]["xf"][0] == 1753, a("state")["layers"][-1]["xf"])
    a("key", vk=RIGHT)
    ctrl(a, "S")
    ctypes.windll.user32.PostMessageW(ctypes.c_void_p(a("state")["hwnd"]), 0x10, 0, 0)
    try:
        gone = a.p.wait(20) == 0
    except Exception:
        gone = False
    check("closed at once after Ctrl+S: it closes, without a question", gone)
    a = app()
    a("open", path=project)
    check("and the project is whole", a("state")["layers"][-1]["xf"][0] == 1754, a("state")["layers"][-1]["xf"])
    quit(a)
finally:
    for x in apps:
        x.close()
    time.sleep(0.5)
    shutil.rmtree(TMP, ignore_errors=True)
print(f"{passes} passed, {len(fails)} failed")
sys.exit(1 if fails else 0)
