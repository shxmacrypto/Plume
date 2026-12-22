"""Plume Notepad on screen, through the test socket (a `--features test-hook` build).

  python apps/notepad/tests/e2e.py <plume-notepad.exe> [--shots DIR] [--lang de] [--theme dark] [names...]

Its own data folders and test registry keys in the temp folder, windows that never take the focus, no real shortcut,
no real folder touched; only the windows this script started are closed. `names`: only these checks (see CHECKS).
With --shots, pictures of the screens of this app's newer parts are written there instead (language, theme).
"""
import ctypes, json, os, shutil, socket, struct, subprocess, sys, tempfile, time
from ctypes import wintypes

sys.stdout.reconfigure(encoding="utf-8")


def option(name, other=None):
    return sys.argv[sys.argv.index(name) + 1] if name in sys.argv else other


EXE = os.path.abspath(sys.argv[1])
SHOTS, LANG, THEME = option("--shots"), option("--lang", "en"), option("--theme", "light")
WORK = os.path.join(tempfile.gettempdir(), "plume-notepad-e2e")
WM_CLOSE, WM_QUERYENDSESSION, WM_ENDSESSION = 0x0010, 0x0011, 0x0016
CTRL_END = dict(vk=0x23, ctrl=True)
user32, gdi32 = ctypes.windll.user32, ctypes.windll.gdi32
user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
port = 47640
ok = fail = 0


def check(cond, what, found=""):
    global ok, fail
    if cond:
        ok += 1
        print("  ok  ", what, flush=True)
    else:
        fail += 1
        print("  FAIL", what, "  ", found, flush=True)


def folder(name):
    d = os.path.join(WORK, name)
    shutil.rmtree(d, ignore_errors=True)
    os.makedirs(d)
    return d


def write(path, data):
    with open(path, "wb") as f:
        f.write(data)


def read(path):
    with open(path, "rb") as f:
        return f.read()


class Np:
    """A Plume Notepad started on the data folder `<root>/data`."""

    def __init__(self, root, *args, lang="en", theme="light"):
        global port
        port += 1
        env = {k: v for k, v in os.environ.items() if not k.startswith("PLUME_")}
        self.data = os.path.join(root, "data")
        env.update(
            LOCALAPPDATA=os.path.join(root, "local"), APPDATA=os.path.join(root, "roaming"), PLUME_NOTEPAD_DIR=self.data,
            PLUME_NOTEPAD_NOACTIVATE="1", PLUME_NOTEPAD_HOTKEY="0", PLUME_NOTEPAD_TEST_PORT=str(port),
            PLUME_NOTEPAD_TEST_HKLM=r"Software\PlumeNotepadE2e\HKLM", PLUME_NOTEPAD_TEST_HKCU=r"Software\PlumeNotepadE2e\HKCU",
            PLUME_CRASH_LOG=os.path.join(root, "crashes.log"), PLUME_SUITE_LANG=lang, PLUME_SUITE_THEME=theme)
        for d in ("local", "roaming", "data"):
            os.makedirs(os.path.join(root, d), exist_ok=True)
        self.p = subprocess.Popen([EXE, *args], env=env, stderr=subprocess.DEVNULL)
        for _ in range(300):
            try:
                self.s = socket.create_connection(("127.0.0.1", port), timeout=30)
                break
            except OSError:
                time.sleep(0.1)
        self.f = self.s.makefile("rw", encoding="utf-8", newline="\n")
        self.hwnd = self.k("state")["hwnd"]

    def k(self, cmd, **more):
        try:
            self.f.write(json.dumps({"cmd": cmd, **more}) + "\n")
            self.f.flush()
            return json.loads(self.f.readline())
        except (OSError, ValueError):
            return {"error": "gone"}

    def key(self, vk, **mods):
        return self.k("key", vk=vk, **mods)

    def tab(self):
        s = self.k("state")
        return s["tabs"][s["active"]]

    def text(self):
        return self.k("text")["text"]

    def texts(self):
        s, out = self.k("state"), []
        for i in range(len(s["tabs"])):
            self.k("tab", i=i)
            out.append(self.text())
        self.k("tab", i=s["active"])
        return out

    def alive(self, secs=1.0):
        try:
            self.p.wait(secs)
            return False
        except subprocess.TimeoutExpired:
            return True

    def post(self, msg, hwnd=None, wp=0):
        user32.PostMessageW(wintypes.HWND(hwnd or self.hwnd), msg, wp, 0)

    def ask(self, msg, wp=0):
        r = ctypes.c_size_t(99)
        user32.SendMessageTimeoutW(wintypes.HWND(self.hwnd), msg, wintypes.WPARAM(wp), wintypes.LPARAM(0), 2, 10000, ctypes.byref(r))
        return r.value

    def quit(self):
        self.k("quit")
        if self.alive(10):
            self.p.kill()  # (only the process this script started)

    def kill(self):
        self.p.kill()
        self.p.wait()

    def shot(self, name, hwnd=None):
        from PIL import Image
        self.k("repaint")
        time.sleep(1.5)
        h, r = wintypes.HWND(hwnd or self.hwnd), wintypes.RECT()
        user32.GetWindowRect(h, ctypes.byref(r))
        w, hh = r.right - r.left, r.bottom - r.top
        user32.GetWindowDC.restype = gdi32.CreateCompatibleDC.restype = wintypes.HDC
        gdi32.CreateCompatibleBitmap.restype = wintypes.HBITMAP
        dc = wintypes.HDC(user32.GetWindowDC(h))
        m = wintypes.HDC(gdi32.CreateCompatibleDC(dc))
        b = wintypes.HBITMAP(gdi32.CreateCompatibleBitmap(dc, w, hh))
        gdi32.SelectObject(m, b)
        user32.PrintWindow(h, m, 2)
        buf = ctypes.create_string_buffer(w * hh * 4)
        gdi32.GetDIBits(m, b, 0, hh, buf, struct.pack("IiiHHIIiiII", 40, w, -hh, 1, 32, 0, 0, 0, 0, 0, 0), 0)
        gdi32.DeleteDC(m)
        gdi32.DeleteObject(b)
        user32.ReleaseDC(h, dc)
        os.makedirs(SHOTS, exist_ok=True)
        Image.frombuffer("RGB", (w, hh), buf.raw, "raw", "BGRX", 0, 1).save(os.path.join(SHOTS, "%s-%s-%s.png" % (name, LANG, THEME)))

    def size(self, w, h):
        user32.SetWindowPos(wintypes.HWND(self.hwnd), None, 0, 0, w, h, 0x0004 | 0x0010)  # (off the screen, Windows draws late)
        time.sleep(0.2)


def free_letter():
    return next(c for c in "ZYXWVUTSRQ" if not os.path.exists(c + ":\\"))


# ---- the checks ----

def two_at_once():
    """Two Plume Notepads on one folder (one as administrator, one not): neither writes over the other's tabs."""
    root = folder("two")
    a = Np(root)
    a.k("type", text="text of the first")
    a.k("flush")
    b = Np(root)
    b.k("type", text="text of the second")
    b.k("pad_new")
    b.k("pad", id=1, do="type", text="pad of the second")
    b.k("flush")
    a.k("type", text="!")
    a.k("flush")
    check(a.k("state")["dir"] != b.k("state")["dir"], "each has its folder", (a.k("state")["dir"], b.k("state")["dir"]))
    b.quit()
    a.quit()
    a = Np(root)
    t = a.texts()
    check("text of the first!" in t, "the first one's text is back", t)
    check("text of the second" in t, "the second one's text too", t)
    check([p["text"] for p in a.k("pads")] == ["pad of the second"], "and its pad", a.k("pads"))
    a.quit()


def disk_full():
    """The texts not saved cannot be written: the window is not closed on them."""
    root = folder("full")
    os.makedirs(os.path.join(root, "data"))
    write(os.path.join(root, "data", "tabs"), b"a file where the folder goes: nothing can be written there")
    a = Np(root)
    a.k("type", text="a long letter")
    time.sleep(2.5)
    check("disk" in (a.k("state")["toast"] or ""), "it is said while typing", a.k("state")["toast"])
    a.post(WM_CLOSE)
    check(a.alive(), "the window stays")
    s = a.k("state")
    check((s.get("dialog") or {}).get("buttons") == ["Close anyway", "Cancel"], "and asks", s.get("dialog"))
    a.key(0x1B)
    check(a.k("state").get("dialog") is None and a.text() == "a long letter", "Cancel: the text is there")
    check(a.ask(WM_QUERYENDSESSION) == 0, "Windows shutting down is asked to wait")
    a.ask(WM_ENDSESSION, 0)
    a.key(0x1B)
    os.remove(os.path.join(root, "data", "tabs"))
    check(a.ask(WM_QUERYENDSESSION) == 1, "not once there is room")
    a.post(WM_CLOSE)
    check(not a.alive(8), "it closes then")
    b = Np(root)
    check(b.text() == "a long letter", "and the text comes back", b.text())
    b.quit()
    root = folder("full2")
    os.makedirs(os.path.join(root, "data"))
    write(os.path.join(root, "data", "tabs"), b"x")
    a = Np(root)
    a.k("type", text="not worth it")
    a.post(WM_CLOSE)
    a.alive()
    a.k("dialog", i=0)
    check(not a.alive(8), "Close anyway closes")


def new_or_missing():
    """A file is "new" only when Windows says it is not there; one that appeared meanwhile is not written over."""
    root = folder("missing")
    a = Np(root)
    p = free_letter() + ":\\notes\\list.txt"
    n = len(a.k("state")["tabs"])
    r = a.k("open", path=p)
    s = a.k("state")
    check(not r["ok"] and len(s["tabs"]) == n and "Couldn't open" in (s["toast"] or ""), "a drive that is not there: an error", (r, s["toast"], s["tabs"]))
    f = os.path.join(root, "new.txt")
    check(a.k("open", path=f)["ok"], "a file that does not exist opens empty")
    a.k("type", text="mine")
    write(f, b"theirs")
    r = a.k("save")
    check(r["dialog"] == "The file was changed" and read(f) == b"theirs", "somebody made it meanwhile: asked first", (r, read(f)))
    a.k("dialog", i=0)
    a.quit()


def drive_away():
    """The tabs of files on a drive that is not there wait for it; those of deleted files go."""
    root = folder("away")
    here, gone = os.path.join(root, "here.txt"), os.path.join(root, "gone.txt")
    write(here, b"here")
    write(gone, b"gone")
    a = Np(root)
    a.k("open", path=here)
    a.k("open", path=gone)
    a.quit()
    f = os.path.join(root, "data", "session.json")
    s = json.loads(read(f))
    away = free_letter() + ":\\notes\\list.txt"
    s["tabs"].insert(0, {**s["tabs"][0], "id": 90, "path": away})
    s["active"] = [i for i, t in enumerate(s["tabs"]) if t["path"] == here][0]
    write(f, json.dumps(s).encode())
    os.remove(gone)
    for n in range(2):
        a = Np(root)
        a.k("active")
        st = a.k("state")
        check([t["path"] for t in st["tabs"]] == [here], "only the file that can be read is shown", st["tabs"])
        check("drive" in (st["toast"] or ""), "and it is said", st["toast"])
        a.k("new_tab")
        a.k("type", text="x")
        a.k("flush")
        a.k("close_tab", i=1)
        a.k("dialog", i=0)
        a.k("tab", i=0)
        a.quit()
    s = json.loads(read(f))
    check([t["path"] for t in s["tabs"]] == [here, away], "the other one waits in the list", s)
    back = os.path.join(root, "back.txt")
    write(back, b"back")
    for t in s["tabs"]:
        if t["path"] == away:
            t["path"] = back
    write(f, json.dumps(s).encode())
    a = Np(root)
    check(sorted(a.texts()) == ["back", "here"] and a.tab()["path"] == here, "its drive is there again: the tab too", (a.texts(), a.tab()))
    a.quit()


def save_as_fails():
    """"Save as" that writes nothing leaves the tab the file it was."""
    root = folder("saveas")
    f = os.path.join(root, "a.txt")
    write(f, b"one")
    a = Np(root)
    a.k("open", path=f)
    a.key(**CTRL_END)
    a.k("type", text=" two \u4e2d")
    bad = os.path.join(root, "no folder", "b.txt")
    r = a.k("save_as", path=bad)
    check(not r["ok"] and a.tab()["path"] == f, "a folder that is not there", (r, a.tab()["path"]))
    r = a.k("save_as", path=os.path.join(root, "c.txt"), enc="ansi")
    check(r["dialog"] is not None, "characters that ANSI has not: asked", r)
    a.key(0x1B)
    check(a.tab()["path"] == f and not os.path.exists(os.path.join(root, "c.txt")), "Cancel: the old name", a.tab()["path"])
    a.k("set_enc", enc="utf8")
    check(a.k("save")["ok"] and read(f).decode() == "one two \u4e2d", "Save writes the old file", read(f))
    a.k("save_as", path=os.path.join(root, "d.txt"))
    check(a.tab()["path"].endswith("d.txt") and not a.tab()["dirty"], "a Save as that works takes the new name")
    a.quit()


def file_emptied():
    """All the text of a file deleted, then the tab closed: asked, as for any other change."""
    root = folder("emptied")
    f = os.path.join(root, "a.txt")
    write(f, b"everything")
    a = Np(root)
    a.k("open", path=f)
    a.key(0x41, ctrl=True)
    a.key(0x2E)
    r = a.k("close_tab")
    check(r["dialog"] is not None, "asked before closing", r)
    a.key(0x1B)
    a.k("new_tab")
    check(a.k("close_tab")["dialog"] is None, "an empty tab without a file closes at once")
    a.quit()


def search_other_tab():
    """A search begun at line 200, gone on in a tab of 3 lines."""
    root = folder("search")
    a = Np(root)
    a.k("type", text="line\n" * 220)
    a.k("select", a=[200, 2], b=[200, 2])
    a.key(0x46, ctrl=True)
    a.k("type", text="line")
    a.k("new_tab")
    a.k("type", text="a")
    a.k("click", id="NewTab")
    a.key(0x46, ctrl=True)
    a.k("tab", i=0)
    a.k("select", a=[200, 2], b=[200, 2])
    a.key(0x46, ctrl=True)
    a.k("tab", i=1)
    a.k("click", id="Field(Find)")
    a.k("type", text="zzz")
    time.sleep(0.4)
    s = a.k("state")
    check("tabs" in s and a.alive(0.5), "the window is still there", s)
    a.quit() if a.alive(0.1) else None


def pads():
    """A pad on a screen that is gone comes back in sight; Alt+F4 closes it as its button does."""
    root = folder("pads")
    a = Np(root)
    p = a.k("pad_new")
    a.k("pad", id=p["id"], do="type", text="buy milk")
    a.quit()
    f = os.path.join(root, "data", "pads.json")
    s = json.loads(read(f))
    size = s["list"][0]["rect"][2:]
    s["list"][0]["rect"] = [30000, 200, *size]
    write(f, json.dumps(s).encode())
    a = Np(root)
    x, y, w, h = a.k("pads")[0]["rect"]
    r = wintypes.RECT()
    user32.GetWindowRect(wintypes.HWND(a.k("pads")[0]["hwnd"]), ctypes.byref(r))
    check(user32.MonitorFromRect(ctypes.byref(r), 0) != 0, "it can be seen", (r.left, r.top, r.right, r.bottom))
    check([r.right - r.left, r.bottom - r.top] == size, "with its size", (r.right - r.left, r.bottom - r.top, size))
    a.post(WM_CLOSE, a.k("pads")[0]["hwnd"])
    time.sleep(0.5)
    check(a.k("pads")[0]["open"] is False, "Alt+F4: closed", a.k("pads"))
    a.quit()
    a = Np(root)
    check(a.k("pads")[0]["hwnd"] is None and a.k("pads")[0]["text"] == "buy milk", "still closed at the next start, its text kept", a.k("pads"))
    a.k("pad", id=1, do="open")
    a.quit()
    a = Np(root)
    check(a.k("pads")[0]["hwnd"] is not None, "one open when Plume Notepad quits comes back", a.k("pads"))
    a.quit()


def settings_open():
    """With the settings open, no key writes in the text behind them."""
    root = folder("settings")
    a = Np(root)
    a.k("type", text="b\na")
    a.k("settings", open=True)
    for vk, m in [(0x74, {}), (0x44, dict(ctrl=True)), (0x4A, dict(ctrl=True)), (0x55, dict(ctrl=True)), (0x4B, dict(ctrl=True, shift=True))]:
        a.key(vk, **m)
    check(a.text() == "b\na", "the text is the same", a.text())
    a.quit()


def two_names():
    """A file with two names (hard link) stays one file."""
    root = folder("links")
    f, g = os.path.join(root, "a.txt"), os.path.join(root, "b.txt")
    write(f, b"old")
    os.link(f, g)
    a = Np(root)
    a.k("open", path=f)
    a.key(**CTRL_END)
    a.k("type", text=" new")
    a.k("save")
    check((read(f), read(g)) == (b"old new", b"old new"), "both names have the new text", (read(f), read(g)))
    a.quit()


def line_commands():
    """The menu of the lines and its keys, one undo step each."""
    root = folder("lines")
    a = Np(root)

    def do(start, how, want, what):
        a.key(0x41, ctrl=True)
        a.key(0x2E)
        a.k("type", text=start)
        a.k("select", a=[0, 0], b=[0, 0])
        how()
        got = a.text()
        a.key(0x5A, ctrl=True)
        check(got == want and a.text() == start, what, (got, a.text()))

    do("a\nb", lambda: a.key(0x44, ctrl=True), "a\na\nb", "Ctrl+D duplicates")
    do("a\nb", lambda: a.key(0x4B, ctrl=True, shift=True), "b", "Ctrl+Shift+K deletes")
    do("a\nb\nc", lambda: a.key(0x4A, ctrl=True), "a b\nc", "Ctrl+J joins")
    do("ab c", lambda: (a.k("select", a=[0, 0], b=[0, 4]), a.key(0x55, ctrl=True, shift=True)), "AB C", "Ctrl+Shift+U")
    do("AB C", lambda: (a.k("select", a=[0, 0], b=[0, 4]), a.key(0x55, ctrl=True)), "ab c", "Ctrl+U")

    def menu(i):
        a.k("click", id="Tool(Lines)")
        for _ in range(100):  # (it can be clicked once it is drawn)
            if any(h["id"] == "Menu(%d)" % i for h in a.k("hits")):
                break
            time.sleep(0.05)
        a.k("click", id="Menu(%d)" % i)

    do("b\na\n10\n9", lambda: menu(6), "9\n10\na\nb", "Sort A to Z")
    do("b\nc\na", lambda: menu(7), "c\nb\na", "Sort Z to A")
    do("x\ny\nx\ny", lambda: menu(8), "x\ny", "Remove repeated lines")
    check(True, "said: %s" % a.k("state")["toast"])
    do("x  \ny\t\nz", lambda: menu(9), "x\ny\nz", "Remove spaces at line ends")
    do("a\nb", lambda: menu(4), "b\na", "Move down")
    a.key(0x4C, ctrl=True, shift=True)
    n = sum(h["id"].startswith("Menu(") for h in a.k("hits"))
    check(n == 11, "Ctrl+Shift+L opens the menu", n)
    a.key(0x1B)
    a.quit()


def find_in_tabs():
    """The matches of every tab: counted, listed, gone to, replaced."""
    root = folder("tabs")
    a = Np(root)
    a.k("type", text="cat one\ndog\ncat two")
    a.k("new_tab")
    a.k("type", text="no pets")
    a.k("new_tab")
    a.k("type", text="a cat, a cat")
    a.k("tab", i=0)
    a.k("select", a=[0, 0], b=[0, 0])
    a.key(0x46, ctrl=True, shift=True)
    a.k("type", text="cat")
    time.sleep(0.4)
    rows = [h["id"] for h in a.k("hits") if h["id"].startswith("Found(")]
    check(rows == ["Found(%d)" % i for i in range(4)], "four rows", rows)

    def at():
        s = a.k("state")
        return s["active"], tuple(s["sel"]["a"]), s["sel"]["text"]

    seen = [at()] + [(a.k("find_next"), at())[1] for _ in range(4)]
    check(seen == [(0, (0, 0), "cat"), (0, (2, 0), "cat"), (2, (0, 2), "cat"), (2, (0, 9), "cat"), (0, (0, 0), "cat")], "F3 goes through them all", seen)
    back = [(a.k("find_next", back=True), at())[1] for _ in range(4)]
    check(back == seen[3::-1], "Shift+F3 back", back)
    a.k("click", id="Found(2)")
    check(at() == (2, (0, 2), "cat") and not a.k("state")["field_focus"], "a row clicked: its tab, ready to type", at())
    a.k("with", text="bird")
    a.k("replace_all")
    check(a.texts() == ["bird one\ndog\nbird two", "no pets", "a bird, a bird"], "Replace all, in every tab", a.texts())
    check(a.k("state")["toast"] == "Replacements: 4. Tabs: 2", "said", a.k("state")["toast"])
    a.key(0x5A, ctrl=True)
    a.k("tab", i=0)
    a.key(0x5A, ctrl=True)
    check(a.texts() == ["cat one\ndog\ncat two", "no pets", "a cat, a cat"], "one undo in each", a.texts())
    a.key(0x46, ctrl=True, shift=True)
    time.sleep(0.3)
    check(not any(h["id"].startswith("Found(") for h in a.k("hits")), "Ctrl+Shift+F again: this tab only")
    a.quit()


def spelling():
    """Wrong words in a note, not in code; the right-click menu mends them."""
    root = folder("spell")
    a = Np(root)
    a.k("type", text="The hosue is big")
    a.k("select", a=[0, 0], b=[0, 0])
    time.sleep(1.5)
    w = a.k("wrong")
    if not w:
        print("       no English dictionary on this PC?")
    check(w == ["hosue"], "the wrong word is known", w)
    r = a.k("right", a=[0, 5])
    items = a.k("menu_items")
    check(r["ok"] and "house" in [i["label"] for i in items], "right click: what could be meant", items)
    a.k("menu", id=next(i["id"] for i in items if i["label"] == "house"))
    a.key(0x1B)
    check(a.text() == "The house is big", "mended", a.text())
    a.key(0x5A, ctrl=True)
    check(a.text() == "The hosue is big", "one undo")
    a.k("right", a=[0, 5])
    a.k("menu", id=91)
    a.key(0x1B)
    check(a.k("wrong") == [], "ignored", a.k("wrong"))
    a.k("select", a=[0, 0], b=[0, 3])
    a.k("right", a=[0, 1])
    check(a.k("state")["sel"]["text"] == "The", "a right click in the selection keeps it")
    a.k("menu", id=92)
    a.key(0x1B)
    a.key(0x23)
    a.key(0x5D)
    check(a.k("menu_items") is not None, "the menu key")
    a.k("menu", id=94)
    a.key(0x1B)
    check(a.text() == " hosue is bigThe", "cut, then pasted", a.text())
    f = os.path.join(root, "a.py")
    write(f, b"hosue = 1  # the hosue wrod")
    a.k("open", path=f)
    time.sleep(1)
    check(a.k("wrong") == [], "not in code", a.k("wrong"))
    a.quit()


CHECKS = [two_at_once, disk_full, new_or_missing, drive_away, save_as_fails, file_emptied, search_other_tab, pads, settings_open, two_names, line_commands, find_in_tabs, spelling]


def shots():
    root = folder("shots")
    a = Np(root, lang=LANG, theme=THEME)
    a.k("setting", key="lang", value=LANG)
    f = os.path.join(root, "shopping.txt")
    write(f, "Shopping list\nmilk\nbread\nMilk chocolate\neggs\n".encode())
    a.k("open", path=f)
    a.k("new_tab")
    a.k("type", text="Arabic: \u0627\u0644\u0633\u0644\u0627\u0645 \u0639\u0644\u064a\u0643\u0645 (hello)\nHebrew: \u05e9\u05dc\u05d5\u05dd \u05e2\u05d5\u05dc\u05dd, milk\n"
                     "Family: \U0001F468\u200d\U0001F469\u200d\U0001F467, flag \U0001F1EB\U0001F1F7, e\u0301te\u0301 milk\nHindi: \u0928\u092e\u0938\u094d\u0924\u0947 \u0926\u0941\u0928\u093f\u092f\u093e\nPlain line, for the width")
    a.k("select", a=[0, 12], b=[0, 30])
    a.shot("joined-letters")
    a.k("select", a=[1, 0], b=[1, 0])
    a.key(0x46, ctrl=True, shift=True)
    a.k("type", text="milk")
    a.shot("find-all-tabs")
    a.k("click", id="Find(Mode)")
    a.size(780, 560)
    a.shot("find-all-tabs-small")
    a.key(0x1B)
    a.k("tab", i=1)
    a.size(1300, 900)
    a.k("click", id="Tool(Lines)")
    a.shot("lines-menu")
    a.key(0x1B)
    a.k("new_tab")
    a.k("type", text="The hosue is big, and the gardn too.\nUne maison trés grande.\n")
    time.sleep(1.5)
    a.k("right", a=[0, 5])
    a.shot("spelling")
    a.key(0x1B)
    a.k("settings", open=True)
    a.k("scroll", y=230)
    a.shot("settings")
    a.k("settings", open=False)
    data = os.path.join(root, "data", "tabs")
    shutil.rmtree(data, ignore_errors=True)
    write(data, b"x")
    a.k("type", text="x")
    a.post(WM_CLOSE)
    a.shot("not-kept")
    a.k("dialog", i=1)
    p = a.k("pad_new")
    a.k("pad", id=p["id"], do="type", text="a pad")
    a.shot("pad", p["hwnd"])
    a.quit() if a.alive(5) else None


if SHOTS:
    shots()
else:
    names = [c.__name__ for c in CHECKS if c.__name__ in sys.argv]
    for c in CHECKS:
        if not names or c.__name__ in names:
            print("%s: %s" % (c.__name__, c.__doc__.strip()), flush=True)
            try:
                c()
            except Exception as e:  # (a window that closed under the script)
                check(False, "the check could be made", repr(e))
    print("%d ok, %d failed" % (ok, fail))
shutil.rmtree(WORK, ignore_errors=True)
sys.exit(1 if fail else 0)
