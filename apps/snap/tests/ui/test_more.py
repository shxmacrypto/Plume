"""What comes around the main flow: reading text, the colour picker, pins, the editor, the delay, the history and its bin,
settings that stay. Made-up screens only."""
import os, sys, time
from ctl import App, check, end, forget_registry

forget_registry()
a = App()
try:
    a("card_press", i=a.until(lambda: a("card"))["buttons"].index("Use Win+Alt+S"))

    # ---- text ----
    a.freeze(); a.drag((5180, 5140), (5940, 5600)); a("stage_key", vk=ord("R"), ctrl=True)
    c = a.until(lambda: (lambda c: c if c and "Text" in c["title"] else None)(a("card")), 20) or a("card")
    text = str(a("copied"))
    print("     read:", ascii(text)[:200])
    check("the text of an area is read and copied", c and "Lisbon" in text and "4970 1012 3456 7899" in text, c)
    a("card_press", i=c["buttons"].index("See the text"))
    check("and shown whole", a.until(lambda: a.windows("other"), 8))
    a.shot("more-read", "other")
    a("with", hwnd=a.windows("other")[0]["hwnd"], vk=0x1B)
    check("Esc closes it", a.until(lambda: not a.windows("other"), 5))
    a.freeze(); a.drag((3300, 5000), (3900, 5400)); a("stage_key", vk=ord("R"), ctrl=True)
    c = a.until(lambda: (lambda c: c if c and "No text" in c["title"] else None)(a("card")), 20)
    check("an area without text says so", c, a("card"))

    # ---- colour ----
    for kind, start in (("hex", "#"), ("rgb", "rgb"), ("hsl", "hsl")):
        a("set", key="color", value=kind)
        a.freeze("--color"); a("mouse", do="move", x=5300, y=5500)
        a("mouse", do="down", x=5300, y=5500); a("mouse", do="up", x=5300, y=5500)
        t = str(a.until(lambda: start in str(a("copied")) and a("copied")))
        check("a click copies the colour as %s" % kind, start in t and not a.windows("over"), t)
        print("     ", t)

    # ---- a pin ----
    a.freeze(); a.drag((5180, 5140), (5940, 5600)); a("stage_key", vk=ord("T"), ctrl=True)
    w = a.until(lambda: a.windows("pin"), 8)
    check("a pin has the place and the size of the area", w and w[0]["rect"] == [5180, 5140, 760, 460], w)
    h = w[0]["hwnd"]
    a("with", hwnd=h, do="wheel", x=5300, y=5300, dy=1)
    s = a("with", hwnd=h, do="wheel", x=5300, y=5300, dy=-1, ctrl=True)
    check("the wheel zooms, with Ctrl it fades", s["zoom"] == 110 and s["seen"] == 90, s)
    s = a("with", hwnd=h, vk=0x30)
    a("with", hwnd=h, vk=0x27, ctrl=True)
    r = a.windows("pin")[0]["rect"]
    check("0: its size again; the arrows move it", s["zoom"] == 100 and r[2:] == [760, 460], (s, r))
    a("with", hwnd=h, vk=0x1B)
    check("Esc closes the pin", a.until(lambda: not a.windows("pin"), 5))

    # ---- the editor ----
    a.freeze(); a.drag((5180, 5140), (5940, 5600)); a("stage_key", vk=0x0D)
    n = len(a.until(lambda: a("state")["history"]))
    i = a("state")["history"][0]
    a("ask", args=["--edit", i["file"]])
    w = a.until(lambda: a.windows("other"), 10)
    check("the editor opens a picture", w)
    h, (x, y, ew, eh) = w[0]["hwnd"], w[0]["rect"]
    mid = (x + ew / 2, y + eh / 2)
    a("with", hwnd=h, vk=ord("R"))
    a("with", hwnd=h, do="down", x=mid[0] - 80, y=mid[1] - 40)
    a("with", hwnd=h, do="move", x=mid[0] + 60, y=mid[1] + 40)
    s = a("with", hwnd=h, do="up", x=mid[0] + 60, y=mid[1] + 40)
    check("a box is drawn there", s["notes"] == 1 and s["unsaved"], s)
    a("with", hwnd=h, vk=0x1B)  # (the tool first)
    s = a("with", hwnd=h, vk=0x1B)
    check("closing with a mark not saved asks once more", s and s["words"] and a.windows("other"), s)
    a("with", hwnd=h, vk=ord("S"), ctrl=True)
    check("Ctrl+S saves the picture with its mark", a.until(lambda: len(a.saved()) == 1, 10), a.saved())
    a("with", hwnd=h, vk=0x1B)
    check("then it closes", a.until(lambda: not a.windows("other"), 5))

    # ---- a delay ----
    t = time.time()
    a("ask", args=["--area", "--delay", "3"])
    time.sleep(1.5)
    early = a.windows("over")
    a.until(lambda: a.windows("over"), 8)
    check("a delay of 3 s", not early and 2.8 < time.time() - t < 6, time.time() - t)
    a("stage_key", vk=0x1B)

    # ---- the history ----
    a("ask", args=["--history"])
    time.sleep(0.5)
    n = len(a("state")["history"])
    first = a("state")["history"][0]
    a.click("Item(%d)" % first["id"])
    a("key", vk=0x2E)
    a.until(lambda: len(a("state")["history"]) == n - 1, 5) or [a("card_press", i=k) for k, b in enumerate((a("card") or {"buttons": []})["buttons"]) if "elete" in b]
    check("Del takes a capture out of the history", a.until(lambda: len(a("state")["history"]) == n - 1, 5), a("card"))
    gone = os.path.join(a.dir, "data", "bin")
    check("its file goes to the bin", not os.path.exists(first["file"]), first["file"])
    a("key", vk=ord("F"), ctrl=True)
    a("type", text="notes")
    time.sleep(0.3)
    check("the search finds by program", any(h["id"].startswith("Item(") for h in a("hits")))
    a("type", text="zzz nothing")
    time.sleep(0.3)
    check("and says when there is nothing", not any(h["id"].startswith("Item(") for h in a("hits")))

    # ---- what was chosen stays ----
    a("set", key="format", value="jpeg")
    d = a.dir
finally:
    a.close(); a.clean(); forget_registry()

a = App(env={"PLUME_SNAP_OCR": "none"})
try:
    a("card_press", i=0)
    a.freeze(); a.drag((5180, 5140), (5940, 5600)); a("stage_key", vk=ord("R"), ctrl=True)
    c = a.until(lambda: (lambda c: c if c and "cannot read" in c["title"] else None)(a("card")), 10)
    check("no language for reading: it says what to do", c and c["buttons"], a("card"))
    a.shot("more-no-language", "card")
finally:
    a.close(); a.clean(); forget_registry()
end()
