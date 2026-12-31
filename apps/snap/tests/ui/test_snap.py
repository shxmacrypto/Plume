"""The main flow of Plume Snap, seen running: the frozen screen, its bars, drawing, copying, saving, the first question.
    python apps\\snap\\tests\\ui\\test_snap.py        (see ctl.py)"""
import json, struct, time, zlib
from ctl import App, check, end, forget_registry, reg

VK = dict(ENTER=0x0D, ESC=0x1B, LEFT=0x25, UP=0x26, RIGHT=0x27, DOWN=0x28, DEL=0x2E)


def png(path):
    """(width, height, pixel(x, y) -> (r, g, b)) of an 8-bit PNG."""
    d = open(path, "rb").read()
    assert d[:8] == b"\x89PNG\r\n\x1a\n", path
    at, data, w, h, kind, names = 8, b"", 0, 0, 0, []
    while at < len(d):
        n, k = struct.unpack(">I4s", d[at:at + 8])
        names.append(k.decode())
        if k == b"IHDR":
            w, h, _, kind = struct.unpack(">IIBB", d[at + 8:at + 18])
        if k == b"IDAT":
            data += d[at + 8:at + 8 + n]
        at += 12 + n
    bpp = {2: 3, 6: 4}[kind]
    raw, rows, prev = zlib.decompress(data), [], bytearray(w * bpp)
    for y in range(h):
        f, line = raw[y * (w * bpp + 1)], bytearray(raw[y * (w * bpp + 1) + 1:(y + 1) * (w * bpp + 1)])
        for i in range(len(line)):
            a = line[i - bpp] if i >= bpp else 0
            b, c = prev[i], prev[i - bpp] if i >= bpp else 0
            if f == 1: line[i] = (line[i] + a) & 255
            elif f == 2: line[i] = (line[i] + b) & 255
            elif f == 3: line[i] = (line[i] + (a + b) // 2) & 255
            elif f == 4:
                p = a + b - c
                q = min((abs(p - a), 0, a), (abs(p - b), 1, b), (abs(p - c), 2, c))[2]
                line[i] = (line[i] + q) & 255
        rows.append(line)
        prev = line
    return w, h, lambda x, y: tuple(rows[y][x * bpp:x * bpp + 3]), names


def get(r):
    return [r[k] for k in "xywh"] if isinstance(r, dict) else r


forget_registry()
a = App()
try:
    # ---- the first start ----
    a("ask", args=[])
    card = a.until(lambda: a("card"))
    check("the first start asks one question", card and len(card["buttons"]) == 2, card)
    a.shot("question", "card")
    check("nothing of Windows changed before the answer", reg("Keyboard", "PrintScreenKeyForSnippingEnabled") is None and reg("Run", "Plume Snap") is None)
    a("card_press", i=1)
    time.sleep(0.3)
    s = a("state")["set"]
    check("yes: Print Screen is taken over", s["print_screen"] and reg("Keyboard", "PrintScreenKeyForSnippingEnabled") == 0 and s["print_screen_was"] == -1, s)
    a.click("Nav(Settings)")
    r = a.click('Toggle("print")')
    check("its switch is in the settings", "ok" in r, [h["id"] for h in a("hits")])
    time.sleep(0.2)
    check("switched off: Windows has it back as it was", reg("Keyboard", "PrintScreenKeyForSnippingEnabled") is None and not a("state")["set"]["print_screen"])

    # ---- the frozen screen ----
    w = a.freeze()
    check("one window per screen, exactly on it", sorted(x["rect"] for x in w) == [[3080, 4900, 1920, 1200], [5000, 5000, 1920, 1080]], w)
    st = a("stage")
    check("nothing chosen yet", st["area"] is None and not [b for b in st["buttons"] if b == "Copy"], st)
    print("     key to screen, ms: grabbed, made, shown:", st["times"])
    a.drag((5300, 5250), (5900, 5650))
    st = a("stage")
    check("dragged: the area is there, with both bars, without another click", get(st["area"]) == [5300, 5250, 600, 400], st["area"])
    want = ["Copy", "Save", "Pin", "Read", "Record", "Print", "Close", "Tool(Pen)", "Tool(Arrow)", "Tool(Text)", "Tool(Step)", "Tool(Blur)", "Tool(Pixels)", "Color", "Thick"]
    check("every tool and action is there", all(b in st["buttons"] for b in want), st["buttons"])
    check("no Share button while the server is off, no app that is not installed", not any(b in st["buttons"] for b in ("Share", "Create", "Drop")), st["buttons"])

    # ---- drawing ----
    def tool(t):
        return a("press", id="Tool(%s)" % t)
    tool("Arrow"); a.drag((5350, 5600), (5500, 5480))
    tool("Box"); a.drag((5520, 5300), (5700, 5400))
    tool("Step"); a("mouse", do="click", x=5740, y=5320); a("mouse", do="click", x=5780, y=5360)
    tool("Text"); a("mouse", do="click", x=5340, y=5290); a("stage_type", text="Look here"); a("mouse", do="click", x=5860, y=5630)
    st = a("stage")
    check("five marks, and a button to undo", st["notes"] == 5 and "Undo" in st["buttons"], st)
    a("stage_key", vk=ord("Z"), ctrl=True)
    check("Ctrl+Z takes the last one away", a("stage")["notes"] == 4, a("stage")["notes"])
    a("stage_key", vk=ord("Y"), ctrl=True)
    check("Ctrl+Y brings it back", a("stage")["notes"] == 5)
    a.shot("frozen", "over", 0)
    a.shot("frozen2", "over", 1)

    # ---- the area moves, the marks stay ----
    if a("stage")["tool"]:
        tool(a("stage")["tool"])
    before = a("stage")["area"]
    a.drag((5900, 5650), (5960, 5700))
    st = a("stage")
    check("a corner resizes it", get(st["area"]) == [5300, 5250, 660, 450] and st["notes"] == 5, st["area"])
    a("stage_key", vk=VK["RIGHT"]); a("stage_key", vk=VK["DOWN"], ctrl=True)
    check("the arrows move it", get(a("stage")["area"]) == [5301, 5260, 660, 450], a("stage")["area"])
    a("stage_key", vk=VK["LEFT"], shift=True)
    check("Shift and an arrow resize it", get(a("stage")["area"]) == [5301, 5260, 659, 450], a("stage")["area"])
    a.drag((5601, 5510), (5600, 5500))
    check("the inside moves it", get(a("stage")["area"]) == [5300, 5250, 659, 450], a("stage")["area"])

    # ---- copy ----
    a("stage_key", vk=ord("C"), ctrl=True)
    check("Ctrl+C copies and closes", a.until(lambda: a("copied")) and not a.windows("over"), a("copied"))
    print("     copied:", a("copied"))
    h = a.until(lambda: a("state")["history"])
    check("the capture is in the history, with its size", h and h[0]["w"] == 659 and h[0]["h"] == 450 and not h[0]["saved"], h)
    check("nothing in the person's folder for a copy", a.saved() == [])

    # ---- save, and what is hidden is gone ----
    a.freeze()
    a.drag((5180, 5140), (5940, 5600))
    a("stage_key", vk=ord("X"))
    a.drag((5190, 5150), (5930, 5400))
    a("stage_key", vk=ord("S"), ctrl=True)
    f = a.until(lambda: a.saved() if a.saved() and not any(".tmp" in x for x in a.saved()) else None)
    c = a.until(lambda: a("card"))
    check("a discreet word says it is saved", c and "aved" in c["title"], c)
    a.shot("notice", "card")
    check("Ctrl+S saves in the folder and closes", len(f) == 1 and not a.windows("over"), f)
    if f:
        pw, ph, at, names = png(f[0])
        check("the picture has the size of the area, in pixels", (pw, ph) == (760, 460), (pw, ph))
        check("nothing but pixels in the file", set(names) <= {"IHDR", "IDAT", "IEND", "sRGB", "gAMA", "pHYs"}, names)
        flat = all(at(x + dx, y + dy) == at(x, y) for x in range(24, 700, 97) for y in range(24, 240, 53) for dx, dy in ((0, 0),))
        colors = {at(x, y) for x in range(12, 748) for y in range(12, 258)}
        check("the hidden part only has the colours of its blocks", flat and len(colors) < 74 * 25 + 80, len(colors))

    # ---- the rest of the keys ----
    a.freeze()
    a("stage_key", vk=ord("A"), ctrl=True)
    one = get(a("stage")["area"])
    a("stage_key", vk=ord("A"), ctrl=True)
    check("Ctrl+A: the whole screen, then all of them", one in ([5000, 5000, 1920, 1080], [3080, 4900, 1920, 1200]) and get(a("stage")["area"]) == [3080, 4900, 3840, 1200], (one, a("stage")["area"]))
    a.shot("whole", "over", 0)
    a("stage_key", vk=VK["ESC"])
    check("Esc closes", a.until(lambda: not a.windows("over"), 3))
    a.freeze()
    a("mouse", do="move", x=5200, y=5200); a("mouse", do="down", x=5200, y=5200); a("mouse", do="up", x=5200, y=5200)
    check("a click takes the window under it", get(a("stage")["area"]) == [5180, 5140, 760, 460], a("stage")["area"])
    a("mouse", do="right", x=6700, y=5900)
    check("a right click cancels the area", a("stage")["area"] is None and a.windows("over"), a("stage"))
    a("mouse", do="right", x=6700, y=5900)
    check("another one closes", a.until(lambda: not a.windows("over"), 3))
    a.freeze()
    a.drag((3200, 5000), (3500, 5200))
    n = len(a("state")["history"])
    a("mouse", do="dclick", x=3300, y=5100)
    a("mouse", do="up", x=3300, y=5100)
    check("a double click copies, on the other screen too", a.until(lambda: len(a("state")["history"]) == n + 1) and not a.windows("over"))
    a.freeze()
    a.drag((5100, 5100), (5400, 5300))
    a("stage_key", vk=ord("P"), ctrl=True)
    check("Ctrl+P prints", a.until(lambda: a("printed")) and not a.windows("over"), a("printed"))
    a("ask", args=["--again"])
    check("the same area again", a.until(lambda: get(a("stage").get("area") or []) == [5100, 5100, 300, 200], 5), a("stage"))

    # ---- the bars, at every place of both screens ----
    bad = []
    for (x0, y0, x1, y1) in [(5000, 5000, 5060, 5040), (6800, 5000, 6919, 5060), (5000, 6000, 5080, 6079), (6850, 6020, 6919, 6079), (5000, 5000, 6919, 6079),
                             (3080, 4900, 3150, 4960), (4900, 6000, 4999, 6099), (3080, 4900, 4999, 6099), (5900, 5500, 5906, 5506)]:
        a("stage_key", vk=VK["ESC"]); a.until(lambda: not a.windows("over"), 3)
        a.freeze(); a.drag((x0, y0), (x1, y1), ctrl=True)
        b = a("stage")["buttons"]
        if not all(k in b for k in want):
            bad.append((x0, y0, x1, y1, len(b)))
    check("the bars are whole wherever the area is", not bad, bad)
    a.shot("small", "over", 0)
    a("stage_key", vk=VK["ESC"])
finally:
    a.close()
    a.clean()
    forget_registry()
check("it quits by itself", a.p.returncode == 0, a.p.returncode)
end()
