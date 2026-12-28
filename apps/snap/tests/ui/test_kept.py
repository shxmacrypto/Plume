"""Nothing captured is lost: a folder that refuses the picture, a dialog that is cancelled, a capture deleted while it is
marked up. Then the window during a recording, a screen that goes away, and the shortcuts being typed. Made-up screens only."""
import ctypes, os, struct, time, zlib
from ctypes import wintypes as w
from ctl import App, check, end, forget_registry

forget_registry()
u, k32 = ctypes.WinDLL("user32"), ctypes.WinDLL("kernel32")
u.SendMessageW.argtypes = u.PostMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]
k32.CreateFileW.restype = w.HANDLE
k32.CreateFileW.argtypes = [w.LPCWSTR, w.DWORD, w.DWORD, ctypes.c_void_p, w.DWORD, w.DWORD, w.HANDLE]
k32.CloseHandle.argtypes = [w.HANDLE]
SAVE = dict(vk=ord("S"), ctrl=True)
SAVE_AS = dict(vk=ord("S"), ctrl=True, shift=True)


def history(a):
    return a("state")["history"]


def said(a, word):
    return a.until(lambda: (lambda c: c if c and word in (c["title"] + " " + c["words"]) else None)(a("card")), 8)


def draw(a, h, off=0):
    """A box in the middle of an editor."""
    x, y, ew, eh = [r for r in a.windows("other") if r["hwnd"] == h][0]["rect"]
    x, y = x + ew / 2 + off, y + eh / 2 + off
    a("with", hwnd=h, vk=ord("R"))
    a("with", hwnd=h, do="down", x=x - 80, y=y - 40)
    a("with", hwnd=h, do="move", x=x + 60, y=y + 40)
    s = a("with", hwnd=h, do="up", x=x + 60, y=y + 40)
    a("with", hwnd=h, vk=0x1B)  # (the tool goes)
    return s


def edit(a, id):
    """The editor of a capture of the history."""
    before = {r["hwnd"] for r in a.windows("other")}
    a("ask", args=["--history"])
    a.click("Item(%d)" % id)
    new = a.until(lambda: [r for r in a.windows("other") if r["hwnd"] not in before], 8)
    time.sleep(0.4)
    return new[0]["hwnd"]


def update(a, h):
    """Its button "Update the capture"."""
    r = [r for r in a.windows("other") if r["hwnd"] == h][0]
    x, y, ew, _ = r["rect"]
    time.sleep(0.3)
    a("with", hwnd=h, do="click", x=x + ew - 175 * r["scale"], y=y + 20 * r["scale"])


def shot(a, *how):
    n = len(history(a))
    a.freeze()
    a.drag((5180, 5140), (5940, 5600))
    a("stage_key", **dict(how[0] if how else dict(vk=0x0D)))
    a.until(lambda: len(history(a)) > n, 8)
    return history(a)[0]


a = App()
try:
    a("ask", args=[])
    a("card_press", i=a.until(lambda: a("card"))["buttons"].index("Use Win+Alt+S"))
    wall = os.path.join(a.dir, "wall")
    open(wall, "w").close()
    good = a("state")["set"]["folder"]

    # ---- the folder refuses ----
    a("set", key="folder", value=os.path.join(wall, "inside"))
    i = shot(a, SAVE)
    check("a folder that refuses: the capture is in the history", len(history(a)) == 1 and not i["saved"] and "captures" in i["file"] and os.path.getsize(i["file"]) > 500, history(a))
    check("with all its pixels", (i["w"], i["h"]) == (760, 460), i)
    c = said(a, "kept in the history")
    check("and it says both", c and c["title"] == "Not saved", a("card"))
    a("set", key="auto_save", value=True)
    i = shot(a)
    check("the same for a copy that is also saved", len(history(a)) == 2 and not i["saved"] and os.path.exists(i["file"]), i)
    a("set", key="auto_save", value=False)

    # ---- Save as, cancelled (no answer is given to the dialog) ----
    i = shot(a, SAVE_AS)
    check("Save as cancelled: the capture is in the history", len(history(a)) == 3 and not i["saved"] and os.path.exists(i["file"]), history(a))

    # ---- the editor ----
    h = edit(a, i["id"])
    s = draw(a, h)
    check("a mark is drawn", s["notes"] == 1 and s["unsaved"], s)
    a("with", hwnd=h, **SAVE_AS)
    time.sleep(1)
    s = a("with", hwnd=h)
    check("cancelled in the editor: the marks are still not saved", s["unsaved"] and len(history(a)) == 3, (s, len(history(a))))
    a("with", hwnd=h, **SAVE)
    c = a.until(lambda: (lambda c: c if c and c["title"] == "Not saved" and "history" not in c["words"] else None)(a("card")), 8)
    check("refused: it says so", c, a("card"))
    s = a("with", hwnd=h, vk=0x1B)
    check("and closing asks first", s and s["unsaved"] and s["words"] and "not saved" in s["words"], s)
    a("set", key="folder", value=good)
    a("with", hwnd=h, **SAVE)
    s = a.until(lambda: (lambda s: s if not s["unsaved"] else None)(a("with", hwnd=h)), 8)
    check("written: it is saved and it says so", s and s["words"] == "Done" and len(a.saved()) == 1, a("with", hwnd=h))
    draw(a, h, 30)
    a("with", hwnd=h, **SAVE)
    a("with", hwnd=h, vk=0x1B)
    check("closed at once after Ctrl+S: it goes when that is written, without a question", a.until(lambda: not a.windows("other"), 8) and len(a.saved()) == 2, a.saved())

    # ---- "Update the capture" ----
    i = shot(a)
    before = open(i["file"], "rb").read()
    h = edit(a, i["id"])
    draw(a, h)
    update(a, h)
    check("the capture is updated in its place", said(a, "Capture updated") or a("state")["toast"] == "Capture updated", a("card"))
    check("the same one, with the mark", history(a)[0]["id"] == i["id"] and open(i["file"], "rb").read() != before and not a.windows("other"), history(a)[0])

    h = edit(a, i["id"])
    draw(a, h, 40)
    a("key", vk=0x2E)  # (the capture chosen in the history goes)
    a.until(lambda: i["id"] not in [x["id"] for x in history(a)], 5)
    new = shot(a)
    check("a number is never given twice", new["id"] > i["id"], (new["id"], i["id"]))
    n, was = len(history(a)), open(new["file"], "rb").read()
    update(a, h)
    a.until(lambda: len(history(a)) > n, 8)
    check("deleted meanwhile: the picture is a new capture", len(history(a)) == n + 1 and not a.windows("other"), len(history(a)))
    check("and no other one is written over", open(new["file"], "rb").read() == was)
    check("it says where it is", said(a, "kept in the history"), a("card"))

    i = history(a)[0]
    h = edit(a, i["id"])
    draw(a, h)
    was, n = open(i["file"], "rb").read(), len(history(a))
    lock = k32.CreateFileW(i["file"], 0x80000000, 0, None, 3, 0, None)
    update(a, h)
    a.until(lambda: len(history(a)) > n, 8)
    k32.CloseHandle(lock)
    check("a file in use: the marks are in a new capture", len(history(a)) == n + 1 and history(a)[0]["id"] != i["id"], len(history(a)))
    check("the old one is whole", open(i["file"], "rb").read() == was)

    # ---- a large picture, its editor closed before the folder has refused it ----
    big = os.path.join(a.dir, "big.png")
    chunk = lambda k, d: struct.pack(">I", len(d)) + k + d + struct.pack(">I", zlib.crc32(k + d))
    bw, bh = 5000, 4000
    with open(big, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">2I5B", bw, bh, 8, 2, 0, 0, 0))
                + chunk(b"IDAT", zlib.compress(b"".join(b"\0" + os.urandom(bw * 3) for _ in range(bh)), 0)) + chunk(b"IEND", b""))
    a("set", key="folder", value=os.path.join(wall, "inside"))
    n = len(history(a))
    a("ask", args=["--edit", big])
    h = a.until(lambda: a.windows("other"), 20)[0]["hwnd"]
    time.sleep(1)
    draw(a, h)
    a("with", hwnd=h, **SAVE)
    for _ in range(3):  # (it waits, it asks, it goes)
        a("with", hwnd=h, vk=0x1B)
    check("closed while it is being saved", not a.windows("other") and len(history(a)) == n, (a.windows("other"), len(history(a)), n))
    a.until(lambda: len(history(a)) > n, 60)
    i = history(a)[0]
    check("then refused: the capture is in the history", len(history(a)) == n + 1 and not i["saved"] and (i["w"], i["h"]) == (bw, bh), i)
    a("set", key="folder", value=good)

    # ---- the window during a capture ----
    main = lambda: a("state")["visible"]
    a("ask", args=[])
    a.until(main, 5)
    a.click("Nav(Home)")
    a.click("Start(Picture, Area)")
    a.until(lambda: a.windows("over"), 8)
    check("the window gives way to a capture asked from it", not main())
    a("stage_key", vk=0x1B)
    check("and comes back", a.until(main, 5))
    for how in ("stop", "opened meanwhile"):
        a.click("Start(Record, Area)")
        a.until(lambda: a.windows("over"), 8)
        a.drag((5200, 5200), (5842, 5562))
        a("press", id="Start")
        going = a.until(lambda: (a("state")["recording"] or {}).get("secs", 0) >= 1, 20)
        check("it stays away during the recording", going and not main(), (going, main()))
        if how != "stop":
            a("ask", args=[])
            check("unless it is opened", a.until(main, 5))
        a("ask", args=["--stop"])
        a.until(lambda: not a("state")["recording"], 30)
        check("and is there after it", a.until(main, 5), how)
    a.click("Start(Record, Area)")
    a.until(lambda: a.windows("over"), 8)
    a.drag((5200, 5200), (5842, 5562))
    a("press", id="Start")
    a.until(lambda: (a("state")["recording"] or {}).get("secs", 0) >= 1, 20)
    a.freeze()
    a("ask", args=["--stop"])
    a.until(lambda: not a("state")["recording"], 30)
    time.sleep(0.5)
    check("the recording ends while the screen is frozen again: not over it", a.windows("over") and not main(), (a.windows("over"), main()))
    a("stage_key", vk=0x1B)
    check("but after it", a.until(main, 5))

    # ---- the shortcuts being typed ----
    a("ask", args=["--settings"])
    st = lambda: (lambda s: (s["typing_key"], s["keys_on"]))(a("state"))
    check("the shortcuts are on", st() == (None, True), st())
    a.click("Key(1)")
    check("while new keys are awaited, they are off", st() == (1, False), st())
    a.click("Nav(Home)")
    check("another page: on again", st() == (None, True), st())
    hwnd = a("state")["hwnd"]
    a.click("Nav(Settings)"); a.click("Key(1)")
    u.SendMessageW(hwnd, 0x0006, 0, 0)  # WM_ACTIVATE: another app
    check("another app in front: on again", st() == (None, True), st())
    a.click("Key(1)")
    u.SendMessageW(hwnd, 0x0010, 0, 0)  # WM_CLOSE: the cross
    check("the window closed: on again", st() == (None, True) and not main(), st())
    a("ask", args=["--settings"])
    a.click("Key(1)")
    u.SendMessageW(hwnd, 0x0101, 0x2C, 0)  # WM_KEYUP: Print Screen alone
    check("Print Screen alone is not taken as new keys", st() == (1, False), st())
    a("print_key", ctrl=True)
    check("Ctrl+Print Screen is", st() == (None, True) and a("state")["set"]["key_window"] == "Ctrl+PrintScreen", a("state")["set"]["key_window"])
    a("print_key", alt=True)
    check("not when nothing is typed", a("state")["set"]["key_window"] == "Ctrl+PrintScreen")
finally:
    a.close(); a.clean(); forget_registry()

# ---- a dialog that answers, and a screen that goes away ----
d = os.path.join(os.environ["TEMP"], "plume-snap-test-kept-%d.png" % os.getpid())
a = App(env={"PLUME_TEST_SAVE": d, "PLUME_SNAP_FAKE_GONE": "60"})
try:
    a("ask", args=[])
    a("card_press", i=0)
    i = shot(a)
    h = edit(a, i["id"])
    draw(a, h)
    a("with", hwnd=h, **SAVE_AS)
    check("Save as in the editor: saved once it is written", a.until(lambda: not a("with", hwnd=h)["unsaved"], 8) and os.path.getsize(d) > 500, a("with", hwnd=h))
    draw(a, h, 40)
    check("a mark made after it is not", a("with", hwnd=h)["unsaved"])
    a("with", hwnd=h, vk=ord("Z"), ctrl=True)
    a("with", hwnd=h, vk=0x1B)
    check("undone: it closes at once", a.until(lambda: not a.windows("other"), 5))

    a.freeze("--record")
    a.drag((5200, 5200), (5842, 5562))
    a("press", id="Start")
    a.until(lambda: a("state")["recording"], 20)
    check("the screen goes away: the recording ends by itself", a.until(lambda: not a("state")["recording"], 30))
    c = said(a, "Recording saved")
    check("what came before is saved, and it says why", c and "no picture of this window or screen" in c["words"] and len(a.saved()) == 1, (a("card"), a.saved()))
finally:
    a.close(); a.clean(); forget_registry()
    if os.path.exists(d):
        os.remove(d)
end()
