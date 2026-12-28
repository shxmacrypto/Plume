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


def environment(root, lang="en", theme="light", **more):
    """What a Plume Notepad of these tests is started with: folders and registry keys of its own."""
    env = {k: v for k, v in os.environ.items() if not k.startswith("PLUME_")}
    env.update(
        LOCALAPPDATA=os.path.join(root, "local"), APPDATA=os.path.join(root, "roaming"), PLUME_NOTEPAD_DIR=os.path.join(root, "data"),
        PLUME_NOTEPAD_NOACTIVATE="1", PLUME_NOTEPAD_HOTKEY="0",
        PLUME_NOTEPAD_TEST_HKLM=r"Software\PlumeNotepadE2e\HKLM", PLUME_NOTEPAD_TEST_HKCU=r"Software\PlumeNotepadE2e\HKCU",
        PLUME_CRASH_LOG=os.path.join(root, "crashes.log"), PLUME_SUITE_LANG=lang, PLUME_SUITE_THEME=theme, **more)
    for d in ("local", "roaming", "data"):
        os.makedirs(os.path.join(root, d), exist_ok=True)
    return env


def launch(root, *args):
    """A launch as Windows makes it, without the test socket: it hands over to the window that is open."""
    return subprocess.Popen([EXE, *args], env=environment(root), stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def main_windows():
    """(window, process) of every Plume Notepad of the program tested, and of no other one."""
    k32, found = ctypes.windll.kernel32, []

    def each(h, _):
        if user32.GetPropW(wintypes.HWND(h), "PlumeNotepadWindow"):
            pid, size, name = wintypes.DWORD(), wintypes.DWORD(1024), ctypes.create_unicode_buffer(1024)
            user32.GetWindowThreadProcessId(wintypes.HWND(h), ctypes.byref(pid))
            k32.OpenProcess.restype = wintypes.HANDLE
            p = wintypes.HANDLE(k32.OpenProcess(0x1000, False, pid))
            if p and k32.QueryFullProcessImageNameW(p, 0, name, ctypes.byref(size)) and os.path.normcase(name.value) == os.path.normcase(EXE):
                found.append((h, pid.value))
            k32.CloseHandle(p)
        return True

    user32.EnumWindows(ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)(each), 0)
    return found


def until(cond, secs=5.0):
    """Waits for something to be true."""
    end = time.time() + secs
    while time.time() < end:
        if cond():
            return True
        time.sleep(0.05)
    return bool(cond())


class Np:
    """A Plume Notepad started on the data folder `<root>/data`."""

    def __init__(self, root, *args, lang="en", theme="light", **more):
        global port
        port += 1
        self.data = os.path.join(root, "data")
        self.p = subprocess.Popen([EXE, *args], env=environment(root, lang, theme, PLUME_NOTEPAD_TEST_PORT=str(port), **more), stderr=subprocess.DEVNULL)
        for _ in range(300):
            if self.p.poll() is not None:
                raise RuntimeError("Plume Notepad ended at its start")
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


def gone_then_back():
    """A Save that fails after "The file is gone" changes nothing: what comes back there is asked about."""
    root = folder("gone")
    d, away = os.path.join(root, "stick"), os.path.join(root, "stick away")
    f = os.path.join(d, "a.txt")
    os.makedirs(d)
    write(f, b"one")
    a = Np(root)
    a.k("open", path=f)
    a.key(**CTRL_END)
    a.k("type", text=" mine")
    os.rename(d, away)
    check(a.k("save")["dialog"] == "The file is gone", "the folder is away: asked")
    a.k("dialog", i=1)
    check("Couldn't save" in (a.k("state")["toast"] or "") and a.tab()["dirty"], "Save: it cannot be written", a.k("state")["toast"])
    os.rename(away, d)
    write(f, b"written by somebody else")
    r = a.k("save")
    check(r["dialog"] == "The file was changed" and read(f) == b"written by somebody else", "back with another text: asked", (r, read(f)))
    # "Save mine", but it goes away while the question is open
    os.rename(d, away)
    a.k("dialog", i=0)
    os.rename(away, d)
    write(f, b"and changed once more, by somebody else")
    r = a.k("save")
    check(r["dialog"] == "The file was changed" and read(f).startswith(b"and changed"), "the same after Save mine", (r, read(f)))
    a.k("dialog", i=0)
    check(read(f) == b"one mine" and not a.tab()["dirty"], "Save mine then writes it", read(f))
    # gone, its folder there: made again; each question asked once
    a.k("type", text="!")
    os.remove(f)
    a.k("save")
    a.k("dialog", i=1)
    check(os.path.exists(f) and read(f) == b"one mine!" and a.k("state")["dialog"] is None, "a deleted file is made again")
    a.k("type", text="\u4e2d")
    a.k("set_enc", enc="ansi")
    os.remove(f)
    a.k("save")
    r = a.k("dialog", i=1)
    check((r["dialog"] or "").startswith("Some characters"), "then ANSI cannot hold a character: asked", r)
    r = a.k("dialog", i=0)
    check(r["dialog"] is None and os.path.exists(f) and read(f) == b"one mine!?" and not a.tab()["dirty"], "Save anyway writes it", r)
    # changed, Save mine, and changed again while the next question is open: Reload shows it, and it is not asked about again
    a.k("type", text="\u4e2d")
    write(f, b"changed outside")
    a.k("save")
    check((a.k("dialog", i=0)["dialog"] or "").startswith("Some characters"), "Save mine, then the ANSI question")
    write(f, b"changed outside, twice")
    check(a.k("dialog", i=0)["dialog"] == "The file was changed", "changed meanwhile: asked")
    a.k("dialog", i=2)
    a.k("type", text="!")
    r = a.k("save")
    check(r["dialog"] is None and not a.tab()["dirty"], "Reload, then a save asks nothing", r)
    # the window closed on the second question: nothing was written, so the next start still asks about the file
    a.k("type", text="\u4e2d")
    a.k("set_enc", enc="ansi")
    os.remove(f)
    a.k("save")
    check((a.k("dialog", i=1)["dialog"] or "").startswith("Some characters"), "gone, Save, then the ANSI question")
    a.quit()
    write(f, b"written by somebody else")
    a = Np(root)
    r = a.k("save")
    check(r["dialog"] == "The file was changed" and read(f) == b"written by somebody else", "closed there: asked at the next start", (r, read(f)))
    a.key(0x1B)
    a.quit()


def list_lost():
    """No list of tabs, but texts not saved: they come back, at every start until a new list is written."""
    root = folder("lost")
    a = Np(root)
    a.k("type", text="a draft")
    a.k("flush")
    a.kill()
    os.remove(os.path.join(root, "data", "session.json"))
    for n in range(2):
        a = Np(root)
        check(a.texts() == ["a draft"], "start %d: the text is there" % (n + 1), a.texts())
        a.kill()
    a = Np(root)
    f = os.path.join(root, "data", "session.json")
    check(until(lambda: os.path.exists(f)), "the new list is written soon")
    a.quit()


def several_files():
    """Several files opened at once while no window is open: one window, a tab for each."""
    root = folder("several")
    files = [os.path.join(root, "%d.txt" % i) for i in range(4)]
    for f in files:
        write(f, b"x")
    start = time.time()
    runs = [launch(root, f) for f in files]
    try:
        until(lambda: sum(p.poll() is None for p in runs) == 1, 12)
        took, left = time.time() - start, [p for p in runs if p.poll() is None]
        check(len(left) == 1 and took < 4.5, "one stays", (len(left), took))
        check(not os.path.exists(os.path.join(root, "data", "second")), "no second data folder")
        s = os.path.join(root, "data", "session.json")
        listed = lambda: sorted(t["path"] for t in json.loads(read(s))["tabs"]) if os.path.exists(s) else []
        check(until(lambda: listed() == files), "every file has its tab", listed())
        for h, pid in main_windows():
            if pid in [p.pid for p in left]:
                user32.PostMessageW(wintypes.HWND(h), WM_CLOSE, 0, 0)
        check(until(lambda: all_ended(runs), 8), "and it closes")
    finally:
        [p.kill() for p in runs if p.poll() is None]


def all_ended(runs):
    return all(p.poll() is not None for p in runs)


def waited_for():
    """In place of notepad.exe, what was started lives until its file is closed (git waits for it)."""
    root = folder("waited")
    f, notepad = os.path.join(root, "message.txt"), r"C:\Windows\System32\notepad.exe"
    write(f, b"")
    running = lambda p, secs=1.0: not until(lambda: p.poll() is not None, secs)
    a = Np(root)
    a.k("type", text="another tab")
    p = launch(root, "--ifeo", notepad, f)
    check(until(lambda: a.tab()["path"] == f), "the file opens in the window", a.tab())
    check(running(p), "it waits")
    check(user32.WaitForInputIdle(wintypes.HANDLE(int(p._handle)), 3000) == 0, "ready, for those who wait for that first")
    q = launch(root, "--ifeo", notepad, f)
    check(running(q), "a second one too")
    a.k("type", text="done")
    a.k("save")
    check(running(p, 0.5), "saved is not closed")
    a.k("close_tab")
    check(until(lambda: all_ended([p, q])), "the tab is closed: both end")
    r = launch(root, f)
    check(until(lambda: r.poll() is not None), "a launch of Plume Notepad itself does not wait")
    r = launch(root, "--ifeo", notepad)
    check(until(lambda: r.poll() is not None), "nor one without a file")
    r = launch(root, "--ifeo", notepad, root)
    check(until(lambda: r.poll() is not None), "nor for what cannot be opened")
    p = launch(root, "--ifeo", notepad, f)
    check(running(p), "it waits again")
    a.kill()
    check(until(lambda: p.poll() is not None), "the window is ended: it ends too")
    # no window yet: it opens one, that a pad keeps alive once closed
    for hidden in (True, False):
        root = folder("waited alone %d" % hidden)
        f = os.path.join(root, "message.txt")
        write(f, b"")
        environment(root)
        pad = {"list": [{"id": 1, "text": "a pad", "rect": [100, 100, 300, 300], "open": True}], "next_id": 2}
        if hidden:
            write(os.path.join(root, "data", "pads.json"), json.dumps(pad).encode())
        p = launch(root, "--ifeo", notepad, f)
        check(until(lambda: len(main_windows()) == 1, 10) and running(p), "no window yet: one opens, and it waits")
        for h, pid in main_windows():
            time.sleep(1)
            user32.PostMessageW(wintypes.HWND(h), WM_CLOSE, 0, 0)
            check(until(lambda: p.poll() is not None), "the window is closed: it ends")
            check(bool(main_windows()) == hidden, "hidden, with its pad" if hidden else "for good", main_windows())
            if hidden:
                os.kill(pid, 9)  # (the window this check opened)
        until(lambda: not main_windows())


def changed_outside():
    """A file another program writes is read again when the window comes back, without making it wait."""
    root = folder("outside")
    f = os.path.join(root, "a.log")
    write(f, b"one\n")
    a = Np(root, PLUME_NOTEPAD_TEST_SLOW_DISK="1200")
    a.k("open", path=f)
    write(f, b"one\ntwo\n")
    t = time.time()
    a.k("active")
    a.k("state")
    check(time.time() - t < 0.8, "the window answers while the disk does not", time.time() - t)
    check(until(lambda: a.text() == "one\ntwo\n"), "the new text is shown", a.text())
    check(not a.tab()["dirty"], "as saved")
    a.key(0x5A, ctrl=True)
    check(a.text() == "one\n", "Ctrl+Z: the text before", a.text())
    a.key(0x59, ctrl=True)
    write(f, b"one\ntwo\nthree\n")
    a.k("active")
    a.key(**CTRL_END)
    a.k("type", text="mine")
    time.sleep(2)
    check(a.text() == "one\ntwo\nmine", "changes typed meanwhile stay", a.text())
    check(a.k("save")["dialog"] == "The file was changed", "and saving asks")
    a.key(0x1B)
    a.quit()


def last_pad():
    """The last pad deleted while the window is closed: nothing is left running."""
    root = folder("lastpad")
    for rest in ("none", "open", "closed"):
        a = Np(root)
        if rest == "none":
            a.k("type", text="a draft")
        ids = [a.k("pad_new")["id"] for _ in range(1 if rest == "none" else 2)]
        if rest == "closed":
            a.k("tray", id=101)
            until(lambda: not a.k("pads")[1]["open"])
        a.post(WM_CLOSE)
        check(until(lambda: a.k("state").get("visible") is False), "the window is closed, the pads stay")
        a.k("pad", id=ids[0], do="delete")
        if rest == "none":
            check(not a.alive(6), "the last pad deleted: it ends")
            a = Np(root)
            check(a.texts() == ["a draft"], "the text not saved comes back", a.texts())
        else:
            check(a.alive(2), "another pad is left (%s): it goes on" % rest)
        a.quit() if a.alive(0.1) else None


def bytes_kept():
    """Bytes not valid in a file are asked about before they are lost, after a restart too."""
    root = folder("bytes")
    old = "\u00e9t\u00e9 ".encode() * 20 + b"\xff"
    f, g = os.path.join(root, "a.txt"), os.path.join(root, "b.txt")
    write(f, old)
    write(g, "\u00e9t\u00e9 ".encode("cp1252") * 20)
    a = Np(root)
    a.k("open", path=f)
    a.k("set_enc", enc="utf16le")
    a.k("open", path=g)
    a.k("reopen", enc="utf8")
    a.k("type", text="x")
    a.quit()
    a = Np(root)
    for i, p in enumerate((f, g)):
        before = read(p)
        a.k("tab", i=i)
        r = a.k("save")
        check(r["dialog"] == "Some bytes would be lost" and read(p) == before, "asked (%d)" % i, r)
        a.k("dialog", i=0)
        check(read(p) != before and not a.tab()["dirty"], "Save anyway writes it")
    a.quit()


def odd_name():
    """A file name that is not valid text does not end the program."""
    root = folder("odd")
    a = Np(root, os.path.join(root, "a\ud800.txt"))
    check(a.alive(0.5) and len(a.k("state")["tabs"]) == 1, "the window is there")
    a.quit()


def drag_and_tab():
    """A selection by the mouse ends with the text it was made in, and with the button."""
    root = folder("drag")
    a = Np(root)
    a.k("type", text="foo hello")
    a.k("mouse", do="down", a=[0, 6], clicks=2)
    a.key(0x2E)
    a.k("mouse", do="move", a=[0, 2])
    check(a.alive(0.5) and a.k("state").get("sel", {}).get("text") == "", "Delete in the middle of a double click", a.k("state").get("sel"))
    a.k("mouse", do="up", a=[0, 2])
    a.k("mouse", do="down", a=[0, 0], clicks=1)
    a.k("new_tab")
    a.k("mouse", do="up", a=[0, 0])
    a.k("tab", i=0)
    a.k("mouse", do="move", a=[0, 3])
    check(a.k("state")["sel"]["text"] == "", "the button let go in another tab", a.k("state")["sel"])
    a.quit()


CHECKS = [
    two_at_once, disk_full, new_or_missing, drive_away, save_as_fails, file_emptied, search_other_tab, pads, settings_open, two_names, line_commands, find_in_tabs, spelling,
    gone_then_back, list_lost, several_files, waited_for, changed_outside, last_pad, bytes_kept, odd_name, drag_and_tab,
]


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
