"""Plume Launcher driven through its test socket, in a throwaway folder: nothing is opened, copied or registered for real
(what would have been is read in `state.actions`), and the shortcut, the files, the apps and the open windows are the test's.

Build first:  cargo build --profile fast -p plume-launcher --features test-hook
Run:          LAUNCHER_EXE=<the built exe> python apps/launcher/tests/e2e.py [words of a test's name]
              (port: LAUNCHER_PORT, 48960; pictures: LAUNCHER_PICTURES, a folder)
              It opens windows: run it on a desktop of its own (docs/ai/global/testing.md).
"""
import ctypes, json, os, random, shutil, socket, subprocess, sys, tempfile, time, winreg
from ctypes import wintypes as w

sys.stdout.reconfigure(encoding="utf-8")
ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", ".."))
EXE = os.environ.get("LAUNCHER_EXE") or os.path.join(ROOT, "target", "fast", "plume-launcher.exe")
PORT = int(os.environ.get("LAUNCHER_PORT") or 48960)
PICTURES = os.environ.get("LAUNCHER_PICTURES")
WORK = os.path.realpath(tempfile.mkdtemp(prefix="plume-launcher-e2e-"))
RUN_KEY = r"Software\PlumeLauncherTest-%d" % os.getpid()
ENTER, ESC, TAB, UP, DOWN, F11 = 0x0D, 0x1B, 0x09, 0x26, 0x28, 0x7A
user, kernel = ctypes.WinDLL("user32"), ctypes.WinDLL("kernel32")


class Launcher:
    def __init__(self, folder=None, **more):
        self.folder = folder or tempfile.mkdtemp(dir=WORK)
        self.apps, self.docs, self.data = (os.path.join(self.folder, d) for d in ("apps", "docs", "data"))
        for d in (self.apps, self.docs):
            os.makedirs(d, exist_ok=True)
        if folder is None:
            for a in ("Paint", "Photo Viewer", "Calculator", "Notes"):
                open(os.path.join(self.apps, a + ".lnk"), "wb").close()
        self.start(**more)

    def start(self, **more):
        env = {k: v for k, v in os.environ.items() if not k.startswith("PLUME_")}
        env.update(LOCALAPPDATA=os.path.join(self.folder, "local"), APPDATA=os.path.join(self.folder, "roaming"), PLUME_LAUNCHER_DIR=self.data,
                   PLUME_LAUNCHER_APPS_DIR=self.apps, PLUME_LAUNCHER_FILE_ROOTS=self.docs, PLUME_LAUNCHER_RUN_KEY=RUN_KEY,
                   PLUME_LAUNCHER_WINDOWS="Budget 2026.xlsx - Excel|Microsoft Excel;Holiday - Paint|Paint", PLUME_LAUNCHER_TEST_PORT=str(PORT),
                   PLUME_SUITE_LANG="en", PLUME_SUITE_THEME="dark", PLUME_CRASH_LOG=os.path.join(self.folder, "crash.log"))
        env.update(more)
        self.p = subprocess.Popen([EXE], env=env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        end = time.time() + 60
        while True:
            try:
                self.s = socket.create_connection(("127.0.0.1", PORT), timeout=40)
                break
            except OSError:
                if time.time() > end or self.p.poll() is not None:
                    self.p.kill()
                    raise RuntimeError("Plume Launcher did not start")
                time.sleep(0.03)
        self.f = self.s.makefile("rw", encoding="utf-8", newline="\n")

    def cmd(self, c, **kw):
        self.f.write(json.dumps(dict(kw, cmd=c)) + "\n")
        self.f.flush()
        out = json.loads(self.f.readline())
        if isinstance(out, dict) and out.get("error"):
            raise RuntimeError("%s %s: %s" % (c, kw, out["error"]))
        return out

    def state(self):
        return self.cmd("state")

    def until(self, what, test, seconds=20):
        end = time.time() + seconds
        while True:
            s = self.state()
            if test(s):
                return s
            if time.time() > end:
                raise AssertionError("%s; rows %s, notice %s, actions %s" % (what, titles(s), s["notice"], s["actions"][-3:]))
            time.sleep(0.03)

    def type(self, text):
        self.cmd("type", text=text)

    def key(self, vk, **mods):
        self.cmd("key", vk=vk, **mods)

    def file(self, *name, text=b"x"):
        p = os.path.join(self.docs, *name)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "wb") as f:
            f.write(text)
        return p

    def ready(self):
        return self.until("ready", lambda s: s["apps_ready"] and s["files"]["built"] and not s["files"]["building"])

    def picture(self, name, **kw):
        if PICTURES:
            os.makedirs(PICTURES, exist_ok=True)
            f = os.path.join(PICTURES, name + ".bmp")
            if os.path.exists(f):
                os.remove(f)
            time.sleep(0.4)   # (the icons)
            self.cmd(*(["swin"] if kw.get("settings") else ["shot"]), **({"sub": "shot"} if kw.get("settings") else {}), file=f)
            end = time.time() + 10
            while not os.path.exists(f) and time.time() < end:
                time.sleep(0.05)
            assert os.path.exists(f), name

    def quit(self):
        try:
            self.cmd("quit")
            self.p.wait(15)
        finally:
            self.s.close()
            if self.p.poll() is None:
                self.p.kill()
                raise AssertionError("did not quit")
        log = os.path.join(self.folder, "crash.log")
        assert not os.path.exists(log), open(log, encoding="utf-8", errors="replace").read()


def titles(s):
    return [r["title"] for r in s["rows"]]


def test_an_app_is_found_opened_and_remembered():
    l = Launcher()
    l.ready()
    l.cmd("show")
    assert titles(l.state()) == []
    l.type("pai")
    s = l.until("Paint first", lambda s: titles(s)[:1] == ["Paint"])
    assert s["rows"][0]["kind"] == "App" and s["rows"][-1]["kind"] == "Web"
    l.picture("app")
    l.key(ENTER)
    s = l.until("opened", lambda s: not s["visible"])
    l.until("opened by Windows", lambda s: s["actions"] == ["open " + os.path.join(l.apps, "Paint.lnk")])
    l.cmd("show")
    assert titles(l.state()) == ["Paint"], "a recent pick"
    # twice Enter: once opened
    l.key(ENTER)
    l.key(ENTER)
    l.until("gone", lambda s: not s["visible"])
    time.sleep(0.3)
    assert len(l.state()["actions"]) == 2
    l.quit()


def test_every_action_of_a_file():
    l = Launcher()
    f = l.file("Work", "budget.txt")
    exe = l.file("setup tool.exe")
    l.ready()
    for act, says in [("Open", "open " + f), ("Open its folder", "reveal " + f), ("Open with\u2026", "openas " + f), ("Copy its path", "copy " + f)]:
        l.cmd("show")
        l.type("budget.t")
        l.until("the file", lambda s: titles(s)[:1] == ["budget.txt"])
        l.key(TAB)
        acts = [a[0] for a in l.state()["actions_open"]]
        l.cmd("click", id="Act(%d)" % acts.index(act))
        l.until(act, lambda s: s["actions"][-1:] == [says] and not s["visible"])
    l.cmd("show")
    l.type("setup tool")
    l.until("the program", lambda s: titles(s)[:1] == ["setup tool.exe"])
    l.key(ENTER, ctrl=True, shift=True)
    l.until("as administrator", lambda s: s["actions"][-1:] == ["runas " + exe] and not s["visible"])
    # pinned first, then no longer
    l.cmd("show")
    assert set(titles(l.state())) == {"budget.txt", "setup tool.exe"}
    i = titles(l.state()).index("setup tool.exe")
    l.cmd("rclick", id="Row(%d)" % i)
    acts = [a[0] for a in l.state()["actions_open"]]
    l.cmd("click", id="Act(%d)" % acts.index("Pin to the top"))
    assert titles(l.state())[0] == "setup tool.exe"
    l.quit()


def test_what_is_saved_renamed_or_deleted_is_known_at_once():
    l = Launcher()
    l.file("old report.txt")
    l.ready()
    built = l.state()["files"]["built"]

    def found(q, want, why):
        # (Windows tells a moment later: the box is opened again until then)
        end = time.time() + 5
        while True:
            l.cmd("hide")
            l.cmd("show")
            l.type(q)
            time.sleep(0.06)
            got = sorted(r["title"] for r in l.state()["rows"] if r["kind"] in ("File", "Folder"))
            if got == sorted(want):
                return
            assert time.time() < end, "%s: %s" % (why, got)

    new = l.file("downloads", "report of today.pdf")
    found("report", ["old report.txt", "report of today.pdf"], "a new file in a new folder")
    os.rename(new, os.path.join(l.docs, "report signed.pdf"))
    found("report", ["old report.txt", "report signed.pdf"], "renamed and moved")
    os.remove(os.path.join(l.docs, "report signed.pdf"))
    found("report", ["old report.txt"], "deleted")
    # a build: its folders are left out, and so many files elsewhere that the whole is read again, or each folder of them
    for i in range(300):
        l.file("app", "node_modules", "m%d" % i, "report.js")
    found("report", ["old report.txt"], "what a program generates")
    for i in range(160):
        l.file("many", "d%d" % i, "thing.txt")
    l.file("zebra.txt")
    found("zebra", ["zebra.txt"], "after a hundred and sixty folders at once")
    # too many to look at each: the whole is read again, while the box answers with what it knew
    for i in range(1200):
        l.file("more", "d%d" % i, "report %d.pdf" % i)
    for i in range(1200):
        os.remove(os.path.join(l.docs, "more", "d%d" % i, "report %d.pdf" % i))
    l.file("more", "d7", "the end.txt")
    end = time.time() + 30
    while True:
        l.cmd("hide")
        l.cmd("show")
        l.type("the end")
        time.sleep(0.1)
        if "the end.txt" in titles(l.state()):
            break
        assert time.time() < end, "after twelve hundred folders at once"
    found("report", ["old report.txt"], "none of those that went")
    print("   index built %d s before, %d items" % (time.time() - built, l.state()["files"]["count"]))
    l.quit()


def test_a_folder_that_goes_away_and_comes_back():
    l = Launcher()
    l.file("treasure map.txt")
    l.ready()

    def found(want):
        # (the box opened again until then: what is lost is read again in the background)
        end = time.time() + 20
        while True:
            l.cmd("hide")
            l.cmd("show")
            l.type("treasure")
            time.sleep(0.06)
            got = [r["title"] for r in l.state()["rows"] if r["kind"] == "File"]
            if got == want:
                return
            assert time.time() < end, got

    found(["treasure map.txt"])
    # (watched, a folder can still be renamed or moved)
    os.rename(l.docs, l.docs + " moved")
    os.makedirs(l.docs)
    l.file("treasure chest.txt")
    l.cmd("rebuild")
    found(["treasure chest.txt"])
    l.file("treasure chest 2.txt")
    found(sorted(["treasure chest.txt", "treasure chest 2.txt"], key=len))
    shutil.rmtree(l.docs)
    found([])
    l.quit()


def test_a_search_typed_before_the_folders_are_read():
    l = Launcher.__new__(Launcher)
    l.folder = tempfile.mkdtemp(dir=WORK)
    l.apps, l.docs, l.data = (os.path.join(l.folder, d) for d in ("apps", "docs", "data"))
    os.makedirs(l.apps)
    for i in range(6000):
        d = os.path.join(l.docs, "f%d" % (i // 5))
        os.makedirs(d, exist_ok=True)
        open(os.path.join(d, "n%d.txt" % i), "wb").close()
    l.file("zz", "zz", "wanted.txt")
    l.start()
    l.cmd("show")
    l.type("wanted")
    s = l.state()
    print("   typed while the folders are read:", s["files"]["building"], titles(s))
    l.until("found without typing again", lambda s: "wanted.txt" in titles(s))
    s = l.until("no longer said to be read", lambda s: not s["files"]["building"])
    l.quit()


def test_what_is_gone_or_refused_is_said():
    l = Launcher()
    f = l.file("letter.txt")
    bad = l.file("plume-test-refused.txt")
    l.ready()
    l.cmd("show")
    l.type("letter")
    l.until("found", lambda s: titles(s)[:1] == ["letter.txt"])
    os.remove(f)
    l.key(ENTER)
    s = l.until("said", lambda s: s["notice"])
    assert s["visible"] and s["notice"] == "It is no longer there" and "letter.txt" not in titles(s) and s["actions"] == []
    l.type("plume-test")
    l.until("found", lambda s: titles(s)[:1] == ["plume-test-refused.txt"])
    l.key(ENTER)
    s = l.until("said", lambda s: s["notice"])
    assert s["visible"] and s["notice"] == "Windows refused" and s["actions"][-1:] == ["open " + bad]
    l.picture("refused")
    l.key(DOWN)
    assert l.state()["notice"] is None
    l.quit()


def test_dates_codes_and_addresses():
    l = Launcher()
    f = l.file("2026-12-28 minutes.txt")
    l.ready()
    l.cmd("show")
    for q, kind, title in [("2026-12-28", "File", os.path.basename(f)), ("12*3", "Calc", "36"), ("0x80070005", "Web", None), ("5 km in m", "Calc", "5000 m"),
                           ("192.168.1.1", "Web", "Open 192.168.1.1"), ("example.com.tr", "Web", "Open example.com.tr"), (l.docs + "\\", "Folder", "docs"),
                           ("lock", "Command", "Lock"), ("excel", "Window", "Budget 2026.xlsx - Excel"), ("bluetooth", "Setting", None)]:
        l.type(q)
        l.until("%s: %s" % (q, kind), lambda s: s["rows"][0]["kind"] == kind and title in (None, s["rows"][0]["title"]))
    l.type("192.168.1.1")
    l.key(ENTER)
    l.until("opened", lambda s: s["actions"] == ["open http://192.168.1.1"])
    l.cmd("show")
    l.type("2026-12-28")
    l.until("the file", lambda s: s["rows"][0]["kind"] == "File")
    l.picture("date")
    # shutting down asks, and Enter pressed again does nothing
    l.type("shut down")
    l.key(ENTER)
    s = l.state()
    assert [a[0] for a in s["actions_open"]] == ["Shut down now", "Cancel"] and s["action"] == 1
    l.key(ENTER)
    assert not any("command" in a for a in l.state()["actions"])
    l.quit()


def test_a_shortcut_taken_by_another_app_is_said():
    mods = 0x4000 | 1 | 2 | 4
    assert user.RegisterHotKey(None, 1, mods, F11), "the test could not take the shortcut"
    try:
        l = Launcher(PLUME_LAUNCHER_HOTKEY="Ctrl+Alt+Shift+F11")
        l.ready()
        assert not l.state()["hotkey_ok"]
        l.cmd("show")
        s = l.state()
        assert s["notice"] and "Alt+Space" in s["notice"] and "Another app" in s["notice"], s["notice"]
        l.picture("shortcut taken")
        l.type("p")
        l.key(DOWN)
        assert l.state()["notice"] is None, "until the next key"
        l.cmd("hide")
        l.cmd("show")
        l.until("drawn", lambda s: any(h["id"] == "Gear" and h["rect"][2] > 100 for h in l.cmd("hits")))
    finally:
        user.UnregisterHotKey(None, 1)
    # the other app has left it: taken the next time the box opens
    l.cmd("hide")
    l.cmd("show")
    s = l.state()
    assert s["hotkey_ok"] and s["notice"] is None
    l.quit()


def test_settings():
    l = Launcher()
    l.file("budget.txt")
    l.ready()
    l.cmd("settings")
    l.until("open", lambda s: s["settings_open"])
    time.sleep(0.3)
    l.picture("settings", settings=True)
    ids = [h["id"] for h in l.cmd("swin", sub="hits")]
    assert 'Toggle("files")' in ids, ids
    l.cmd("swin", sub="click", id='Toggle("files")')
    l.until("nothing kept", lambda s: s["files"]["count"] == 0 and not os.path.exists(os.path.join(l.data, "files.bin")))
    l.file("budget late.txt")
    l.cmd("show")
    l.type("budget")
    time.sleep(0.3)
    assert not any(r["kind"] == "File" for r in l.state()["rows"])
    l.cmd("swin", sub="click", id='Toggle("files")')
    l.until("found again", lambda s: "budget late.txt" in titles(s))
    l.file("budget later.txt")
    l.until("and watched again", lambda s: (l.cmd("show"), l.type("budget"), time.sleep(0.1)) and "budget later.txt" in titles(l.state()))
    l.cmd("swin", sub="close")
    l.quit()
    # what was chosen is there the next time
    saved = json.load(open(os.path.join(l.data, "settings.json"), encoding="utf-8"))
    assert saved["files"] is True and saved["hotkey"] == "Alt+Space"
    l.start()
    l.cmd("show")
    l.type("budget")
    l.until("the index of last time", lambda s: "budget late.txt" in titles(s))
    l.quit()


def test_a_short_name_of_ones_own():
    l = Launcher()
    f = l.file("Work", "budget of the year.txt")
    l.ready()

    def act(name):
        l.key(TAB)
        l.cmd("click", id="Act(%d)" % [a[0] for a in l.state()["actions_open"]].index(name))

    l.cmd("show")
    l.type("photo v")
    act("Give it a short name")
    assert l.state()["naming"] == ""
    l.type("zz")
    l.picture("naming")
    s = l.state()
    assert s["naming"] == "zz" and s["query"] == "photo v", "the search is kept meanwhile"
    l.key(ENTER)
    s = l.state()
    assert s["naming"] is None and s["query"] == "photo v" and titles(s)[0] == "Photo Viewer"
    l.type("zz")
    assert titles(l.state())[0] == "Photo Viewer"
    l.picture("named")
    # Esc gives up the name only; a click beside the field too
    l.type("paint")
    act("Give it a short name")
    l.type("nope")
    l.key(ESC)
    s = l.state()
    assert s["visible"] and s["naming"] is None and s["query"] == "paint"
    act("Give it a short name")
    l.type("nope")
    l.cmd("click", id="Row(0)")
    s = l.state()
    assert s["visible"] and s["naming"] is None and s["actions"] == []
    l.type("nope")
    assert "Paint" not in titles(l.state())
    # a file, its name on the disk, after a restart; then it is gone, and so is its name
    l.type("budget of")
    l.until("the file", lambda s: titles(s)[:1] == [os.path.basename(f)])
    act("Give it a short name")
    l.type("B")
    l.key(ENTER)
    l.quit()
    l.start()
    l.ready()
    l.cmd("show")
    l.type("b")
    assert titles(l.state())[0] == os.path.basename(f)
    os.remove(f)
    l.key(ENTER)
    l.until("said", lambda s: s["notice"] == "It is no longer there")
    l.type("b")
    assert os.path.basename(f) not in titles(l.state())
    l.type("zz")
    act("Remove its short name")
    l.type("zz")
    assert titles(l.state()) == ["Search the web for \u201czz\u201d"]
    l.quit()


def test_sites_searched_by_a_short_name():
    l = Launcher()
    l.ready()
    l.cmd("show")
    l.type("yt cats & dogs")
    l.picture("site")
    assert titles(l.state())[0] == "YouTube \u00b7 cats & dogs"
    l.key(ENTER)
    l.until("opened", lambda s: s["actions"] == ["open https://www.youtube.com/results?search_query=cats%20%26%20dogs"])
    l.cmd("settings")
    l.until("open", lambda s: s["settings_open"])
    time.sleep(0.3)
    sw = lambda sub, **kw: (l.cmd("swin", sub=sub, **kw), time.sleep(0.1))[0]
    for _ in range(3):
        sw("scroll", dy=-3)
    l.picture("settings searches", settings=True)
    sw("click", id="AddSearch")
    l.picture("sheet", settings=True)
    sw("type", text="ex")
    sw("ekey", vk=TAB)
    sw("type", text="https://example.com/")
    sw("ekey", vk=ENTER)
    assert sw("state")["draft"][3] == "Address"
    l.picture("sheet wrong", settings=True)
    sw("type", text="www.example.com/find?s=%s")
    sw("click", id="Save")
    assert sw("state")["draft"] is None
    assert l.state()["settings"]["searches"][-1] == {"key": "ex", "name": "example.com", "url": "https://www.example.com/find?s={q}"}
    # a name taken, then another; the name of a site stays when its address does
    sw("click", id="EditSearch(0)")
    sw("type", text="W")
    sw("click", id="Save")
    assert sw("state")["draft"][3] == "Key"
    sw("type", text="y")
    sw("click", id="Save")
    assert l.state()["settings"]["searches"][0] == {"key": "y", "name": "YouTube", "url": "https://www.youtube.com/results?search_query={q}"}
    sw("click", id="RemoveSearch(3)")
    sw("click", id="AddSearch")
    sw("ekey", vk=ESC)
    assert sw("state")["draft"] is None and [s["key"] for s in l.state()["settings"]["searches"]] == ["y", "w", "maps", "ex"]
    sw("close")
    l.quit()
    l.start(PLUME_SUITE_LANG="fr", PLUME_SUITE_THEME="light")
    l.cmd("show")
    l.type("ex deux mots")
    l.key(ENTER)
    l.until("opened", lambda s: s["actions"] == ["open https://www.example.com/find?s=deux%20mots"])
    l.cmd("show")
    l.type("w Orl\u00e9ans")
    l.key(ENTER)
    l.until("in the language", lambda s: s["actions"][-1] == "open https://fr.wikipedia.org/w/index.php?search=Orl%C3%A9ans")
    l.cmd("show")
    l.type("pai")
    l.key(TAB)
    l.picture("actions fr light")
    l.cmd("settings")
    time.sleep(0.4)
    l.cmd("swin", sub="scroll", dy=-9)
    l.cmd("swin", sub="click", id="EditSearch(1)")
    l.picture("sheet fr light", settings=True)
    l.quit()


def test_files_held_by_another_program_at_the_start():
    """What was pinned before and what is picked meanwhile are both there once the files can be read."""
    l = Launcher()
    l.ready()
    l.cmd("show")
    l.type("paint")
    l.key(TAB)
    l.cmd("click", id="Act(%d)" % [a[0] for a in l.state()["actions_open"]].index("Pin to the top"))
    l.cmd("set", key="engine", value="ecosia")
    l.quit()
    names = [os.path.join(l.data, n) for n in ("history.json", "settings.json")]
    kernel.CreateFileW.restype = w.HANDLE
    held = [kernel.CreateFileW(n, 0x80000000, 0, None, 3, 0, None) for n in names]
    l.start()
    l.until("started", lambda s: s["apps_ready"])
    l.cmd("show")
    l.type("notes")
    l.key(ENTER)
    l.until("opened", lambda s: s["actions"])
    s = l.state()
    assert s["settings"]["engine"] == "google" and s["history"] == 1
    for h in held:
        kernel.CloseHandle(w.HANDLE(h))
    l.cmd("show")
    s = l.state()
    assert titles(s) == ["Paint", "Notes"] and s["settings"]["engine"] == "ecosia", (titles(s), s["settings"])
    l.quit()
    assert len(json.load(open(names[0], encoding="utf-8"))["picks"]) == 2


def test_weeks_of_use():
    """Opened, typed in and closed hundreds of times while files come and go: nothing grows, nothing is slow."""
    l = Launcher()
    for i in range(200):
        l.file("set %d" % (i % 10), "photo %d.jpg" % i)
    l.ready()
    handle = kernel.OpenProcess(0x1000 | 0x400, False, l.p.pid)

    def counts():
        n = w.DWORD()
        kernel.GetProcessHandleCount(handle, ctypes.byref(n))
        return n.value, user.GetGuiResources(handle, 0), user.GetGuiResources(handle, 1)

    words = ["ph", "photo 1", "paint", "5 km in mi", "2026-12-28", "excel", "é", "((((", "lock", "C:\\", "example.com", "bluetooth", "…", "photo 19", "\u5199\u771f", " "]
    pick = random.Random(240)
    slow, first = 0, None
    for turn in range(400):
        l.cmd("show")
        for q in pick.sample(words, 3):
            l.type(q)
            for _ in range(pick.randrange(3)):
                l.key(pick.choice([DOWN, UP, 0x22, 0x21]))
        if turn % 5 == 0:
            p = l.file("set %d" % (turn % 10), "photo new %d.jpg" % turn)
            if turn % 10 == 0:
                os.remove(p)
        l.key(TAB)
        l.key(ESC)
        s = l.state()
        slow = max(slow, s["show_ms"] or 0)
        l.key(ENTER) if pick.random() < 0.3 and s["rows"] and s["rows"][s["sel"]]["kind"] != "Command" else l.key(ESC)
        l.cmd("hide")
        if turn == 80:
            first = counts()
    time.sleep(1)
    last = counts()
    print("   handles, GDI, USER: %s then %s; slowest first image %.1f ms" % (first, last, slow))
    assert last[0] < first[0] + 40 and last[1] < first[1] + 20 and last[2] < first[2] + 10, (first, last)
    kernel.CloseHandle(handle)
    l.quit()


def main():
    want = [a.lower() for a in sys.argv[1:]]
    tests = [(n, f) for n, f in globals().items() if n.startswith("test_") and all(x in n for x in want)]
    failed = 0
    for n, f in tests:
        t = time.time()
        try:
            f()
            print("ok   %s (%.1f s)" % (n, time.time() - t))
        except Exception as e:
            failed += 1
            print("FAIL %s: %s: %s" % (n, type(e).__name__, e))
            for folder, _, names in os.walk(WORK):
                if "crash.log" in names:
                    print(open(os.path.join(folder, "crash.log"), encoding="utf-8", errors="replace").read())
                    os.remove(os.path.join(folder, "crash.log"))
            if LAST and LAST.poll() is None:
                LAST.kill()
                LAST.wait(10)
    try:
        winreg.DeleteKey(winreg.HKEY_CURRENT_USER, RUN_KEY)
    except OSError:
        pass
    shutil.rmtree(WORK, ignore_errors=True)
    print("%d passed, %d failed" % (len(tests) - failed, failed))
    return 1 if failed else 0


LAST = None
_start = Launcher.start


def _remember(self, **more):
    """(the program of a test that failed is ended, by its number)"""
    global LAST
    try:
        _start(self, **more)
    finally:
        LAST = getattr(self, "p", None)


Launcher.start = _remember

if __name__ == "__main__":
    sys.exit(main())
