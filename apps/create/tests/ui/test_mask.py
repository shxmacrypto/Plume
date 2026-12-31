# Painting on a mask with the brush and the eraser: hide and show a photo, soft and hard, undo, a text, the red veil, the way out.
#   python test_mask.py <plume-create.exe built with --features test-hook> [folder for pictures]
import ctypes, os, shutil, sys, tempfile, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from ctl import App
from PIL import Image

EXE = sys.argv[1]
PICS = sys.argv[2] if len(sys.argv) > 2 else None
TMP = tempfile.mkdtemp(prefix="plume-create-mask-")
fails, passes, n = [], 0, 0


def check(name, ok, info=""):
    global passes
    if ok:
        passes += 1
        print("  ok  ", name)
    else:
        fails.append(name)
        print("  FAIL", name, info)


def drag(p, q):
    p, q = a("doc_to_win", x=p[0], y=p[1]), a("doc_to_win", x=q[0], y=q[1])
    a("drag", x=p["x"], y=p["y"], x2=q["x"], y2=q["y"], steps=12)


def out():
    """The picture as it would be exported."""
    global n
    n += 1
    return Image.open(a("export", path=os.path.join(TMP, f"o{n}.png"))["path"]).convert("RGBA")


def screen(name=None):
    """The window as it is painted."""
    f = os.path.join(TMP, "shot.bmp")
    if os.path.exists(f):
        os.remove(f)
    time.sleep(0.3)
    a("shot", file=f)
    for _ in range(100):
        if os.path.exists(f):
            break
        time.sleep(0.1)
    time.sleep(0.1)
    im = Image.open(f).convert("RGB")
    if name and PICS:
        os.makedirs(PICS, exist_ok=True)
        im.save(os.path.join(PICS, name + ".png"))
    return im


def seen(im, x, y):
    p = a("doc_to_win", x=x, y=y)
    k = ctypes.windll.user32.GetDpiForWindow(ctypes.c_void_p(a("state")["hwnd"])) / 96
    return im.getpixel((round(p["x"] * k), round(p["y"] * k)))


def press(id):
    """A click on something of the panel, brought in view first (whole: its middle can be under the list of layers)."""
    for dy in [0] + [-1] * 9 + [1] * 12:
        hits = a("hits")
        if dy:
            tab = next(h["rect"] for h in hits if h["id"] == "Seg(Tab, 0)")
            a("wheel", x=tab[0] + 20, y=tab[1] + 120, dy=dy)
            hits = a("hits")
        if any(h["id"] == id for h in hits):
            return a("click", id=id)
    check("found: " + id, False, [h["id"] for h in hits])


def mask_there():
    return a("state")["layers"][-1]["mask"]


photo = os.path.join(TMP, "blue.png")
Image.new("RGB", (800, 600), (20, 60, 200)).save(photo)
BLUE = (20, 60, 200, 255)
a = App(EXE, port=48214, data=os.path.join(TMP, "data"), env={"PLUME_SUITE_THEME": "dark", "PLUME_SUITE_LANG": sys.argv[3] if len(sys.argv) > 3 else "en"})
try:
    time.sleep(0.8)
    a("open", path=photo)
    a("click", id="Tool(Move)")
    a("click", id=a.hit("LayerRow(")[0]["id"])
    a("click", id="Tool(Brush)")
    check("no mask: the brush has no choice to make", not a.hit("Seg(PaintOn"))
    a("click", id="Tool(Move)")
    press("Act(MaskAdd)")
    check("a mask is added", mask_there())
    screen("added")
    press("Act(MaskPaint)")
    st = a("state")
    check("Paint the mask: the eraser, on the mask", st["tool"] == "Eraser" and st["mask_paint"], (st["tool"], st["mask_paint"]))
    a("slider", sl="BrushSize", value=100)
    a("slider", sl="BrushHard", value=100)
    a("slider", sl="BrushOpacity", value=100)
    steps, layers = a("state")["history"], len(a("state")["layers"])
    drag((200, 300), (600, 300))
    im = out()
    check("the eraser hides", im.getpixel((400, 300))[3] == 0 and im.getpixel((400, 100)) == BLUE, (im.getpixel((400, 300)), im.getpixel((400, 100))))
    st = a("state")
    check("one step to undo, no layer more", st["history"][0] == steps[0] + 1 and len(st["layers"]) == layers, (steps, st["history"]))
    a("key", vk=ord("B"))
    check("B keeps the mask", a("state")["mask_paint"] and a("state")["tool"] == "Brush")
    check("no colour in the bar on a mask", len(a.hit("Swatch(Brush")) == 1, [h["id"] for h in a.hit("Swatch")])
    drag((350, 300), (450, 300))
    im = out()
    check("the brush shows again, the photo untouched", im.getpixel((400, 300)) == BLUE and im.getpixel((230, 300))[3] == 0, (im.getpixel((400, 300)), im.getpixel((230, 300))))
    check("still no layer more", len(a("state")["layers"]) == layers)

    # --- little by little, soft edges ---
    a("key", vk=ord("E"))
    a("slider", sl="BrushOpacity", value=50)
    drag((200, 500), (600, 500))
    v = out().getpixel((400, 500))[3]
    check("half of the opacity hides half", 118 <= v <= 137, v)
    a("slider", sl="BrushOpacity", value=100)
    a("slider", sl="BrushHard", value=0)
    drag((200, 100), (600, 100))
    col = [out().getpixel((400, 100 + d))[3] for d in (0, 25, 49, 60)]
    check("a soft edge", col[0] < 30 and 40 < col[1] < 215 and col[2] > 225 and col[3] == 255, col)

    # --- undo, redo, invert ---
    a("key", vk=ord("Z"), ctrl=True)
    check("undone", out().getpixel((400, 100)) == BLUE)
    a("key", vk=ord("Y"), ctrl=True)
    check("done again", out().getpixel((400, 100))[3] < 30)
    press("Act(MaskInvert)")
    im = out()
    check("inverted", im.getpixel((230, 300)) == BLUE and im.getpixel((700, 300))[3] == 0, (im.getpixel((230, 300)), im.getpixel((700, 300))))
    a("key", vk=ord("Z"), ctrl=True)

    # --- the veil: on the screen only ---
    was = seen(screen(), 700, 300)
    hidden = seen(screen("painting"), 230, 300)
    press("Toggle(SeeMask)")
    im = screen("seen")
    red = seen(im, 230, 300)
    check("see the mask: red where it hides", a("state")["see_mask"] and red[0] > hidden[0] + 50 and red[0] > red[1] + 60 and red[0] > red[2] + 60, (hidden, red))
    check("and nothing where it shows", seen(im, 700, 300) == was, (was, seen(im, 700, 300)))
    check("the veil is not in the picture", out().getpixel((230, 300))[3] == 0)
    drag((650, 200), (750, 200))
    v = seen(screen(), 675, 200)
    check("the veil follows the eraser", v[0] > v[2] + 60, v)
    press("Toggle(SeeMask)")
    v = seen(screen(), 230, 300)
    check("the veil goes", v == hidden, (hidden, v))

    # --- a mask switched off is switched on by the first stroke ---
    press("Toggle(MaskOn)")
    check("mask off: the whole photo", out().getpixel((230, 300)) == BLUE and not a("state")["layers"][-1]["mask_on"])
    a("slider", sl="BrushHard", value=100)
    drag((650, 400), (750, 400))
    check("painted on: active again", a("state")["layers"][-1]["mask_on"] and out().getpixel((700, 400))[3] == 0)
    a("key", vk=ord("Z"), ctrl=True)
    check("undone: off as before", not a("state")["layers"][-1]["mask_on"])
    a("key", vk=ord("Y"), ctrl=True)

    # --- a project keeps the mask ---
    project = os.path.join(TMP, "m.plumecreate")
    a("save", path=project)
    kept = out()
    a("open", path=project)
    check("saved and opened again: the same", out().tobytes() == kept.tobytes())

    # --- back to the layer, and a mask removed ---
    a("click", id=a.hit("LayerRow(")[0]["id"])
    a("key", vk=ord("E"))
    check("still on the mask", a("state")["mask_paint"])
    press("Seg(PaintOn, 0)")
    check("Layer: the photo itself again", not a("state")["mask_paint"])
    press("Seg(PaintOn, 1)")
    press("Act(MaskDelete)")
    check("removed: the whole photo, and the brushes paint the layer", out().getpixel((230, 300)) == BLUE and not a("state")["mask_paint"] and not a.hit("Seg(PaintOn"))

    # --- a text has its mask too ---
    whole = out()
    a("click", id="Tool(Move)")
    a("click", id="Act(AddText)")
    a("key", vk=0x1B)
    a("click", id=a.hit("LayerRow(")[0]["id"])
    press("Act(MaskAdd)")
    press("Act(MaskPaint)")
    st = a("state")
    x, y, w, h, _ = st["layers"][-1]["xf"]
    before = out()
    a("slider", sl="BrushSize", value=400)
    drag((x - w / 2 - 20, y), (x + w / 2 + 20, y))
    after = out()
    check("a text hidden with the eraser", "text" in st["layers"][-1]["kind"] and before.tobytes() != after.tobytes() and after.tobytes() == whole.tobytes(), st["layers"][-1])
    a("key", vk=ord("Z"), ctrl=True)
    check("and back", out().tobytes() == before.tobytes())
finally:
    a.close()
    time.sleep(0.5)
    shutil.rmtree(TMP, ignore_errors=True)
print(f"{passes} passed, {len(fails)} failed")
sys.exit(1 if fails else 0)
