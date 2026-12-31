"""Plume Clipboard driven through its test socket, in a throwaway folder: the clipboard, the keyboard, the mouse and the
settings of the PC are not touched (what would be copied, pasted or opened is written in a file instead).

Build first:  cargo build --profile fast -p plume-clipboard --features test-hook
Run:          CLIPBOARD_EXE=<the built exe> python apps/clipboard/tests/ui/test_clipboard.py [words of a test's name]
              (port: CLIPBOARD_PORT, 48930). It opens windows: run it on a desktop of its own (docs/ai/global/testing.md).
"""
import json, os, shutil, socket, subprocess, sys, tempfile, time, winreg

sys.stdout.reconfigure(encoding="utf-8")
ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "..", ".."))
EXE = os.environ.get("CLIPBOARD_EXE") or os.path.join(ROOT, "target", "fast", "plume-clipboard.exe")
PORT = int(os.environ.get("CLIPBOARD_PORT") or 48930)
WORK = tempfile.mkdtemp(prefix="plume-clipboard-ui-")
RUN_KEY = r"Software\PlumeClipboardTest-%d" % os.getpid()
ENTER, ESC, DEL, UP, DOWN = 0x0D, 0x1B, 0x2E, 0x26, 0x28
DAY = 86400


def fnv(text, kind=0):
    """The fingerprint of a text in the log (`store::hash`)."""
    h = 0xCBF29CE484222325 ^ kind
    for b in text.encode("utf-8"):
        h = ((h ^ b) * 0x100000001B3) & (1 << 64) - 1
    return "[fnv %016x]" % h


def environment(folder, **more):
    env = {k: v for k, v in os.environ.items() if not k.startswith("PLUME_")}
    env.update(LOCALAPPDATA=os.path.join(folder, "local"), APPDATA=os.path.join(folder, "roaming"), PLUME_CLIPBOARD_DIR=os.path.join(folder, "data"),
               PLUME_CLIPBOARD_NOACTIVATE="1", PLUME_CLIPBOARD_HOTKEY="none", PLUME_CLIPBOARD_LISTEN="0", PLUME_CLIPBOARD_RUN_KEY=RUN_KEY,
               PLUME_CLIPBOARD_FAKE_INPUT=os.path.join(folder, "input.log"), PLUME_SUITE_LANG="en", PLUME_SUITE_THEME="dark",
               PLUME_CRASH_LOG=os.path.join(folder, "crash.log"))
    env.update(more)
    return env


class Clip:
    def __init__(self, folder=None, **more):
        self.folder = folder or tempfile.mkdtemp(dir=WORK)
        self.log = os.path.join(self.folder, "input.log")
        os.makedirs(self.folder, exist_ok=True)
        env = environment(self.folder, PLUME_CLIPBOARD_TEST_PORT=str(PORT), **more)
        self.p = subprocess.Popen([EXE], env=env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        end = time.time() + 60
        while True:
            try:
                self.s = socket.create_connection(("127.0.0.1", PORT), timeout=40)
                break
            except OSError:
                if time.time() > end or self.p.poll() is not None:
                    self.p.kill()
                    raise RuntimeError("Plume Clipboard did not start")
                time.sleep(0.05)
        self.f = self.s.makefile("rw", encoding="utf-8", newline="\n")

    def cmd(self, c, win=None, quick=False, **kw):
        if win:
            kw["win"] = win
        self.f.write(json.dumps(dict(kw, cmd=c)) + "\n")
        self.f.flush()
        out = json.loads(self.f.readline())
        if isinstance(out, dict) and out.get("error"):
            raise RuntimeError("%s %s: %s" % (c, kw, out["error"]))
        if not quick:
            time.sleep(0.08)   # painted again: the next click finds what it wants
        return out

    def state(self):
        return self.cmd("state")

    def pick(self, words):
        """A click on a line of the open menu."""
        lines = self.state()["menu"]
        self.cmd("click", id="Menu(%d)" % lines.index(words))

    def panel(self, c="state", **kw):
        return self.cmd(c, win="panel", **kw)

    def chosen(self):
        s = self.panel()
        return s["list"][s["sel"]].get("item") if s["list"] else None

    def add(self, text, **kw):
        return self.cmd("add", kind="text", text=text, **kw)["id"]

    def open_panel(self):
        self.cmd("open_panel", x=300, y=200, target=1)

    def done(self):
        """What was written, pasted or opened so far."""
        try:
            return open(self.log, encoding="utf-8").read().splitlines()
        except FileNotFoundError:
            return []

    def ids(self):
        return [i["id"] for i in self.state()["items"]]

    def close(self):
        try:
            self.cmd("quit")
        except Exception:
            pass
        try:
            self.p.wait(timeout=15)
        except subprocess.TimeoutExpired:
            self.p.kill()
            raise RuntimeError("Plume Clipboard did not quit")


def eq(got, want, words=""):
    if got != want:
        raise AssertionError("%s: %r, not %r" % (words, got, want))


def until(right, seconds=10):
    end = time.time() + seconds
    while not right():
        if time.time() > end:
            return False
        time.sleep(0.05)
    return True


def a_digit_in_the_menu_of_changes_pastes_once(c):
    for t in ["one", "two", "Hello You"]:
        last = c.add(t)
    # Windows says a key, then the sign it writes: "2" on a QWERTY keyboard, "&" for the first key of an AZERTY one
    for vk, sign, form in [(0x32, "2", "Lower"), (0x31, "&", "Upper"), (0x62, "2", "Lower")]:
        before = len(c.done())
        c.open_panel()
        c.panel("key", vk=0x45, ctrl=True)
        eq(c.panel()["changes"], ["UPPER CASE", "lower case"])
        c.panel("key", vk=vk, quick=True)
        c.panel("type", text=sign)
        new = c.done()[before:]
        eq(len(new), 2, "one copy and one paste: %s" % new)
        assert new[0].startswith("clipboard <- #%d %s " % (last, form)) and new[1].startswith("paste"), new
        c.open_panel()
        s = c.panel()
        eq((s["open"], s["query"]), (True, ""), "nothing typed")
        c.panel("key", vk=ESC)
    # with nothing typed, a digit is still a line; and in the menu, the sign alone too
    before = len(c.done())
    c.open_panel()
    c.panel("key", vk=0x32, quick=True)
    c.panel("type", text="2")
    assert "item #%d" % (last - 1) in c.done()[-1], c.done()
    c.open_panel()
    c.panel("key", vk=0x45, ctrl=True)
    c.panel("type", text="1")
    assert "Upper" in c.done()[-1], c.done()
    c.open_panel()
    c.panel("key", vk=0x20, ctrl=True, quick=True)
    c.panel("type", text=" ")
    s = c.panel()
    eq((s["query"], len(s["marks"])), ("", 1), "Ctrl+Space")
    c.panel("type", text="h 2")
    eq(c.panel()["query"], "h 2", "typed after it")


def an_old_item_unpinned_stays(c):
    old = c.add("an old address", ago=60 * DAY)
    c.cmd("pin", id=old, on=True)
    c.add("new")
    c.cmd("prune")
    c.cmd("rclick", id="Row(%d)" % old)
    c.pick("Unpin")
    eq(c.state()["toast"], "Unpinned")
    c.cmd("prune")
    assert old in c.ids(), "gone within the minute"
    # the same with Ctrl+P in the panel
    again = c.add("another", ago=60 * DAY)
    c.cmd("pin", id=again, on=True)
    c.open_panel()
    eq(c.chosen(), again)
    c.panel("key", vk=0x50, ctrl=True)
    c.cmd("prune")
    assert again in c.ids(), "gone within the minute"


def what_is_written_in_a_snippet_waits(c):
    it = c.add("from the history")
    c.cmd("go", page="snippets")
    c.cmd("click", id="NewSnippet")
    c.cmd("type", text="Signature")
    c.cmd("click", id="Field(Body)")
    c.cmd("type", text="Best,\nMe")
    draft = c.state()["draft"]
    eq((draft["name"], draft["text"]), ("Signature", "Best,\nMe"))
    c.cmd("click", id="Nav(History(All))")
    s = c.state()
    eq((s["draft"], s["edit_for"]), (draft, "None"), "on the history")
    c.cmd("key", vk=ESC)
    c.cmd("go", page="settings")
    c.cmd("go", page="snippets")
    eq(c.state()["draft"], draft, "back on the snippets")
    c.cmd("click", id="Field(Name)")
    c.cmd("type", text="My signature")
    # a snippet made of an item meanwhile: both are there in the end
    c.cmd("go", page="all")
    c.cmd("key", vk=DOWN)
    c.cmd("click", id="RowSnippet(%d)" % it)
    s = c.state()
    eq([(x["name"], x["text"]) for x in s["snippets"]], [("My signature", "Best,\nMe")])
    eq((s["draft"]["id"], s["draft"]["text"], s["edit_for"]), (None, "from the history", "Some(Name)"))
    c.cmd("click", id="Save")
    eq(len(c.state()["snippets"]), 2)
    # opened and not changed, or empty: nothing waits, the list is shown again
    c.cmd("click", id="Snippet(%d)" % s["snippets"][0]["id"])
    assert c.state()["draft"]
    c.cmd("go", page="all")
    eq(c.state()["draft"], None, "nothing was changed")
    c.cmd("go", page="snippets")
    c.cmd("click", id="NewSnippet")
    c.cmd("go", page="all")
    eq(c.state()["draft"], None, "nothing was written")
    # changed, then Cancel or Esc: given up
    c.cmd("go", page="snippets")
    c.cmd("click", id="Snippet(%d)" % s["snippets"][0]["id"])
    c.cmd("click", id="Field(Name)")
    c.cmd("type", text="Other")
    c.cmd("go", page="all")
    c.cmd("go", page="snippets")
    eq(c.state()["draft"]["name"], "Other")
    c.cmd("key", vk=ESC)
    eq(c.state()["draft"], None, "Esc on their page")
    eq(c.state()["snippets"][0]["name"], "My signature")


def lines_end_as_windows_wants(c):
    c.cmd("snippet", name="Sig", trigger=";sig", text="Best,\nMe")
    c.cmd("snippet", name="Copied", trigger=";cop", text="a\r\nb")
    for trigger, text in [(";sig", "Best,\r\nMe"), (";cop", "a\r\nb")]:
        c.open_panel()
        c.panel("type", text=trigger)
        c.panel("key", vk=ENTER)
        assert fnv(text) in c.done()[-2], (trigger, c.done()[-2:])
    c.add('{"a":1}')
    c.open_panel()
    c.panel("key", vk=0x45, ctrl=True)
    eq(c.panel()["changes"][0], "Tidy JSON")
    c.panel("key", vk=ENTER)
    assert fnv('{\r\n  "a": 1\r\n}') in c.done()[-2], c.done()[-2:]
    # a text copied elsewhere goes back as it came
    c.add("x\ny")
    c.open_panel()
    c.panel("key", vk=ENTER)
    assert fnv("x\ny") in c.done()[-2], c.done()[-2:]
    eq([s["text"] for s in c.state()["snippets"]], ["Best,\nMe", "a\r\nb"], "kept as they were written")


def the_chosen_line_stays_the_same_item(c):
    ids = [c.add("item %d" % n) for n in range(12)]   # the panel: 11, 10, 9...
    c.open_panel()
    for _ in range(4):
        c.panel("key", vk=DOWN)
    fifth = c.chosen()
    eq(fifth, ids[7])
    c.panel("key", vk=0x50, ctrl=True)
    s = c.panel()
    eq((s["sel"], c.chosen()), (0, fifth), "pinned, the first line")
    c.panel("key", vk=0x50, ctrl=True)
    eq([i["id"] for i in c.state()["items"] if i["pin"] is not None], [], "Ctrl+P twice")
    eq(c.chosen(), fifth)
    # pinned with the mouse (the pointer chooses its line), then a copy that arrives: the choice stays on that item
    other = c.panel()["list"][3]["item"]
    c.panel("rclick", id="Row(3)")
    eq((c.panel()["sel"], c.chosen()), (0, other), "pinned with the mouse")
    c.panel("key", vk=DOWN)
    eq(c.chosen(), fifth)
    c.add("arrived meanwhile")
    eq((c.panel()["sel"], c.chosen()), (2, fifth), "a copy arrived")
    c.panel("key", vk=ENTER)
    assert "item #%d" % fifth in c.done()[-1], c.done()[-1]
    # opened again: the first line
    c.open_panel()
    for _ in range(3):
        c.panel("key", vk=DOWN)
    c.panel("key", vk=ESC)
    c.add("the newest")
    c.open_panel()
    s = c.panel()
    eq(s["sel"], 0, "the first line")
    # deleted: the next one is chosen; typed or another kind: the first line
    c.panel("key", vk=DOWN)
    after = c.panel()["list"][2]["item"]
    c.panel("key", vk=DEL)
    eq(c.chosen(), after, "the next line")
    c.panel("key", vk=0x5A, ctrl=True)
    eq(c.panel()["sel"], 1, "brought back")
    c.panel("type", text="item")
    eq(c.panel()["sel"], 0, "a search")
    c.panel("key", vk=DOWN)
    c.panel("key", vk=0x27)
    eq(c.panel()["sel"], 0, "a kind")


def opening_does_not_hold_the_app(c):
    link = c.add("https://example.org/a")
    c.cmd("add", kind="text", text="something else")
    c.open_panel()
    c.panel("key", vk=DOWN)
    at = time.time()
    c.panel("key", vk=ENTER, ctrl=True)
    c.panel("key", vk=ENTER, ctrl=True)
    assert time.time() - at < 1, "the window waited"
    eq(c.done(), ["open https://example.org/a"], "once")
    # meanwhile: the minute timer, a copy, the panel
    c.cmd("prune")
    c.add("copied meanwhile")
    s = c.panel()
    eq((s["open"], s["notice"]), (True, None))
    assert until(lambda: c.panel()["notice"] == "Could not open it"), c.panel()["notice"]
    eq(c.panel()["open"], True)
    # the panel opened again since then hears nothing of it
    c.panel("key", vk=ENTER, ctrl=True)
    c.panel("key", vk=ESC)
    c.open_panel()
    time.sleep(1.6)
    eq(c.panel()["notice"], None)
    c.panel("key", vk=ESC)
    # from the window
    c.cmd("go", page="links")
    c.cmd("key", vk=DOWN)
    c.cmd("click", id="RowOpen(%d)" % link)
    c.open_panel()
    c.cmd("prune")
    assert until(lambda: c.state()["toast"] == "Could not open it"), c.state()["toast"]
    # Ctrl+Enter on a text, which is nothing to open: said at once
    text = c.add("only words")
    c.cmd("go", page="all")
    c.cmd("click", id="Row(%d)" % text)
    eq(c.state()["toast"], "Copied")
    c.cmd("key", vk=DOWN)
    c.cmd("key", vk=ENTER, ctrl=True)
    eq(c.state()["toast"], "Could not open it", "a text")


opening_does_not_hold_the_app.env = {"PLUME_CLIPBOARD_OPEN": "1500 fails"}


def the_panel_goes_once_a_link_is_open(c):
    c.add("https://example.org/a")
    c.open_panel()
    c.panel("key", vk=ENTER, ctrl=True)
    assert until(lambda: not c.panel()["open"], 3)
    # a file that is there, or not: the question is the same
    c.cmd("add", kind="files", files=[r"\\no-such-server\share\a.txt"])
    c.open_panel()
    c.panel("key", vk=ENTER, ctrl=True)
    assert until(lambda: not c.panel()["open"], 3)
    eq(c.done(), ["open https://example.org/a", r"open \\no-such-server\share\a.txt"])


def pictures(folder):
    d = os.path.join(folder, "data", "images")
    return sorted(os.listdir(d))


def the_pictures_follow_the_encryption(c):
    ids = [c.cmd("add", kind="image", w=300 + n, h=200, hue=n * 20)["id"] for n in range(8)]
    names = lambda ext: sorted(["%d.%s" % (i, ext) for i in ids] + ["%d-t.%s" % (i, ext) for i in ids])
    eq(pictures(c.folder), names("dat"))
    c.cmd("set", key="encrypt", value=False)
    assert until(lambda: pictures(c.folder) == names("png"), 20), pictures(c.folder)
    # one is held by another program when it is switched on again: that is said, and done as soon as it can be
    import ctypes
    k = ctypes.WinDLL("kernel32")
    k.CreateFileW.restype, k.CloseHandle.argtypes = ctypes.c_void_p, [ctypes.c_void_p]
    held = k.CreateFileW(ctypes.c_wchar_p(os.path.join(c.folder, "data", "images", "%d.png" % ids[3])), 0x80000000, 0, None, 3, 0, None)
    c.cmd("set", key="encrypt", value=True)
    try:
        assert until(lambda: c.state()["unsaved"], 20), "nothing said"
        eq([n for n in pictures(c.folder) if n.endswith(".png")], ["%d.png" % ids[3]])
    finally:
        k.CloseHandle(held)
    assert until(lambda: pictures(c.folder) == names("dat"), 25), pictures(c.folder)
    assert until(lambda: not c.state()["unsaved"], 10)
    # left in clear by an older version: sealed at the next start
    c.close()
    images = os.path.join(c.folder, "data", "images")
    os.remove(os.path.join(images, "%d.dat" % ids[0]))
    open(os.path.join(images, "%d.png" % ids[0]), "wb").write(b"a clear picture")
    again = Clip(c.folder)
    c.p, c.s, c.f = again.p, again.s, again.f
    assert until(lambda: pictures(c.folder) == names("dat"), 20), pictures(c.folder)


def ctrl_v_is_not_the_shortcut(c):
    c.cmd("go", page="settings")
    c.cmd("scroll", y=520)
    c.cmd("click", id="Hotkey")
    c.cmd("key", vk=0x56, ctrl=True)
    s = c.state()
    eq((s["capturing"], s["settings"]["hotkey"], s["hotkey_error"]), (True, "Ctrl+Shift+V", "Another app uses it: try other keys."))
    c.cmd("key", vk=0x56, ctrl=True, alt=True)
    eq(c.state()["settings"]["hotkey"], "Ctrl+Alt+V")


def the_start_with_windows_is_read_again(c):
    c.cmd("go", page="settings")
    eq(c.state()["autostart"], False)
    c.cmd("scroll", y=5000)
    c.cmd("click", id='Toggle("autostart")')
    eq(c.state()["autostart"], True)
    # Plume Suite or Windows switches it off
    k = winreg.OpenKey(winreg.HKEY_CURRENT_USER, RUN_KEY, 0, winreg.KEY_ALL_ACCESS)
    winreg.DeleteValue(k, "Plume Clipboard")
    c.cmd("go", page="all")
    c.cmd("go", page="settings")
    eq(c.state()["autostart"], False, "what Windows says")
    c.cmd("scroll", y=5000)
    c.cmd("click", id='Toggle("autostart")')
    assert "--background" in winreg.QueryValueEx(k, "Plume Clipboard")[0], "one click turns it on"
    k.Close()


def what_a_right_click_offers(c):
    a = c.add("from the first site", app="chrome.exe", site="example.com")
    b = c.add("https://other.example/x", app="chrome.exe", site="other.example")
    d = c.add("from a program", app="winword.exe")
    c.cmd("rclick", id="Row(%d)" % b)
    chrome = "Google Chrome"
    eq(c.state()["menu"], ["Copy", "Open the link", "Pin", "", "Show only %s" % chrome, "Show only other.example", "",
                           "Never keep copies from %s" % chrome, "Never keep copies from other.example", "", "Delete"])
    c.cmd("click", id="MenuShut")
    eq((c.state()["menu"], c.state()["items"][1]["pin"]), (None, None), "a click beside it only closes it")
    # one site, then one program; the chip shows everything again
    c.cmd("rclick", id="Row(%d)" % b)
    c.pick("Show only other.example")
    eq((c.state()["rows"], c.state()["only"]), ([b], 'Site("other.example")'))
    c.cmd("rclick", id="Row(%d)" % b)
    c.pick("Show only %s" % chrome)
    eq(c.state()["rows"], [b, a])
    c.cmd("click", id="OnlyClear")
    eq(c.state()["rows"], [d, b, a])
    # a site is found by its name
    c.cmd("click", id="Search")
    c.cmd("type", text="example.com")
    eq(c.state()["rows"], [a], "the search")
    c.cmd("type", text="")
    c.cmd("key", vk=ESC)
    # the site is not kept any more, the rest of the program is; what was kept stays
    c.cmd("rclick", id="Row(%d)" % b)
    c.pick("Never keep copies from other.example")
    eq(c.state()["settings"]["ignored_sites"], ["other.example"])
    eq(c.cmd("capture", text="no", app="chrome.exe", site="www2.other.example")["kept"], False)
    eq(c.cmd("capture", text="yes", app="chrome.exe", site="example.com")["kept"], True)
    assert b in c.ids()
    # with the keyboard: the Menu key, the arrows, Enter
    c.cmd("key", vk=0x5D)
    eq(c.state()["menu_at"], 0)
    c.cmd("key", vk=UP)
    c.cmd("key", vk=ENTER)
    assert b not in c.ids(), "Delete is the last line"
    c.cmd("key", vk=0x5A, ctrl=True)
    assert b in c.ids(), "brought back"
    c.cmd("key", vk=0x79, shift=True)
    c.cmd("key", vk=ESC)
    eq(c.state()["menu"], None)


def a_lower_limit_asks_first(c):
    ids = [c.add("copy %d" % n, ago=(20 - n) * DAY) for n in range(15)]
    c.cmd("pin", id=ids[0], on=True)
    c.cmd("go", page="settings")
    eq(c.state()["used"]["items"], 14)
    # typed: not a number, too small, then one that takes four away
    c.cmd("click", id="LimitOpen(Items)")
    c.pick("Another number…")
    eq(c.state()["typing"], "Items")
    for wrong in ("many", "3"):
        c.cmd("type", text=wrong)
        c.cmd("click", id="NumberOk")
        eq((c.state()["toast"], c.state()["settings"]["max_items"]), ("Type a number from 10 to 50000", 500), wrong)
    c.cmd("click", id="Field(Number)")
    c.cmd("type", text="10")
    c.cmd("key", vk=ENTER)
    eq((c.state()["dialog"], len(c.ids())), ({"to": 10, "gone": 4}, 15), "asked first")
    c.cmd("click", id="DialogCancel")
    eq((c.state()["settings"]["max_items"], len(c.ids())), (500, 15), "nothing happened")
    # days, from the list: yes
    c.cmd("click", id="LimitOpen(Days)")
    c.pick("7 days")
    gone = c.state()["dialog"]["gone"]
    c.cmd("click", id="DialogOk")
    s = c.state()
    eq((s["settings"]["days"], len(s["items"]), s["dialog"]), (7, 15 - gone, None))
    assert gone == 13 and ids[0] in c.ids(), (gone, "the pin stays")
    # nothing would go: no question
    c.cmd("click", id="LimitOpen(Room)")
    c.pick("50 MB")
    eq((c.state()["dialog"], c.state()["settings"]["max_mb"]), (None, 50))
    # Esc gives up what is typed
    c.cmd("click", id="LimitOpen(Days)")
    c.pick("Another number…")
    c.cmd("type", text="45")
    c.cmd("key", vk=ESC)
    eq((c.state()["typing"], c.state()["settings"]["days"]), (None, 7))


def it_says_it_does_not_start_with_windows(c):
    c.add("something")
    eq((c.state()["banner"], c.state()["autostart"]), (True, False), "said, and nothing turned on by itself")
    c.cmd("click", id="StartOn")
    eq((c.state()["banner"], c.state()["autostart"]), (False, True))
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, RUN_KEY) as k:
        assert "--background" in winreg.QueryValueEx(k, "Plume Clipboard")[0]
    # turned off in the settings: on purpose, not said again
    c.cmd("go", page="settings")
    c.cmd("scroll", y=5000)
    c.cmd("click", id='Toggle("autostart")')
    c.cmd("go", page="all")
    eq((c.state()["autostart"], c.state()["banner"]), (False, False))


def the_answer_no_is_kept(c):
    c.add("something")
    c.cmd("click", id="StartNo")
    eq((c.state()["banner"], c.state()["autostart"]), (False, False))
    c.close()
    again = Clip(c.folder)
    c.p, c.s, c.f = again.p, again.s, again.f
    eq(c.state()["banner"], False, "said once")


def the_days(c):
    for n, ago in enumerate([400 * DAY, 30 * DAY, 9 * DAY, 3 * DAY, DAY, 0]):
        c.add("copy %d" % n, ago=ago)
    now = time.time()
    day = lambda n, f: time.strftime(f, time.localtime(now - n * DAY)).replace(" 0", " ")
    eq(c.state()["days"], ["Today", "Yesterday", day(3, "%A"), day(9, "%B %d"), day(30, "%B %d") + (day(30, ", %Y") if day(30, "%Y") != day(0, "%Y") else ""),
                           day(400, "%B %d, %Y")])


the_days.settings = {"days": 0}


def closed_it_goes_on(c):
    """The cross only hides the window; killed, or the session ended, the history is there at the next start."""
    import ctypes
    u = ctypes.WinDLL("user32")
    c.add("before the cross", app="chrome.exe", site="example.com")
    u.PostMessageW(ctypes.c_void_p(c.state()["hwnd"]), 0x10, None, None)
    assert until(lambda: not c.state()["visible"], 5)
    eq(c.cmd("capture", text="while it is closed")["kept"], True)
    assert until(lambda: not c.state()["dirty"], 5)
    time.sleep(0.5)
    c.p.kill()
    c.p.wait()
    again = Clip(c.folder)
    c.p, c.s, c.f = again.p, again.s, again.f
    eq([(i["text"], i["site"]) for i in c.state()["items"]], [("while it is closed", ""), ("before the cross", "example.com")], "after a crash")
    # Windows ends the session right after a copy
    c.add("at the last moment")
    u.SendMessageW(ctypes.c_void_p(c.state()["hwnd"]), 0x16, ctypes.c_void_p(1), None)
    c.p.kill()
    c.p.wait()
    again = Clip(c.folder)
    c.p, c.s, c.f = again.p, again.s, again.f
    eq(c.state()["items"][0]["text"], "at the last moment", "after the end of the session")


def settings_of_the_version_before(c):
    s = c.state()["settings"]
    eq((s["max_items"], s["days"], s["max_mb"], s["ignored"], s["ignored_sites"]), (1000, 365, 0, ["mine.exe"], []))


settings_of_the_version_before.settings = {"theme": "dark", "max_items": 1000, "days": 365, "max_image_mb": 25, "ignored": ["mine.exe"]}


def one_copy_runs(_):
    """Started several times at once, as by quick clicks: one is left. The program is copied, so that the Plume Clipboard of
    this PC (another folder) is not concerned."""
    folder = tempfile.mkdtemp(dir=WORK)
    exe = os.path.join(folder, "plume-clipboard.exe")
    shutil.copy(EXE, exe)
    env = environment(folder)
    ps = [subprocess.Popen([exe, *a], env=env, stdin=subprocess.DEVNULL) for a in [["--background"], [], [], ["--background"], []]]
    try:
        assert until(lambda: sum(p.poll() is None for p in ps) == 1, 20), "%d copies" % sum(p.poll() is None for p in ps)
        time.sleep(1)
        eq(sum(p.poll() is None for p in ps), 1)
        # closed and started again at once: the new one waits, then runs
        off = subprocess.run([exe, "--unregister"], env=env, timeout=20)
        ps.append(subprocess.Popen([exe, "--background"], env=env, stdin=subprocess.DEVNULL))
        time.sleep(3)
        eq((off.returncode, [p.poll() is None for p in ps]), (0, [False] * 5 + [True]))
    finally:
        for p in ps:
            if p.poll() is None:
                p.kill()
                p.wait()


TESTS = [a_digit_in_the_menu_of_changes_pastes_once, an_old_item_unpinned_stays, what_is_written_in_a_snippet_waits, lines_end_as_windows_wants,
         the_chosen_line_stays_the_same_item, opening_does_not_hold_the_app, the_panel_goes_once_a_link_is_open, the_pictures_follow_the_encryption,
         ctrl_v_is_not_the_shortcut, the_start_with_windows_is_read_again, what_a_right_click_offers, a_lower_limit_asks_first,
         it_says_it_does_not_start_with_windows, the_answer_no_is_kept, the_days, closed_it_goes_on, settings_of_the_version_before, one_copy_runs]


def main():
    words, bad = sys.argv[1:], 0
    for t in TESTS:
        if words and not all(w in t.__name__ for w in words):
            continue
        c = None
        try:
            folder = tempfile.mkdtemp(dir=WORK)
            if hasattr(t, "settings"):
                os.makedirs(os.path.join(folder, "data"))
                with open(os.path.join(folder, "data", "settings.json"), "w") as f:
                    json.dump(t.settings, f)
            try:
                winreg.DeleteKey(winreg.HKEY_CURRENT_USER, RUN_KEY)
            except OSError:
                pass
            c = None if t is one_copy_runs else Clip(folder, **getattr(t, "env", {}))
            t(c)
            print("ok   ", t.__name__)
        except Exception as e:
            bad += 1
            print("FAIL ", t.__name__, "|", type(e).__name__, str(e)[:600])
        finally:
            if c:
                try:
                    c.close()
                except Exception as e:
                    bad += 1
                    print("FAIL ", t.__name__, "| at the end:", e)
    try:
        winreg.DeleteKey(winreg.HKEY_CURRENT_USER, RUN_KEY)
    except OSError:
        pass
    shutil.rmtree(WORK, ignore_errors=True)
    print("%d failed" % bad)
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
