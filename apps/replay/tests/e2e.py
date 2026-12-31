"""Plume Replay end to end, through its test socket (a `--features test-hook` build).

  python apps/replay/tests/e2e.py <plume-replay.exe> [part ...] [--shots DIR]

The parts: clip, chain, watch, shape, page, frame, library, tray, settings, first, away, quit, held, card, lacks (all of them when none
is named; each has a folder and a port of its own, so several can run at the same time).

Everything happens on a Windows desktop that nobody sees: the script starts itself again there. No window on the screen,
no key, no pointer, no sound, and nothing of the real screen: the game is made up (pictures drawn by the graphics card,
a few notes), its clips go in a temporary folder, and "deleted" ones in a folder beside them. Only what this script
started is ended. The files are read by this script itself, and decoded whole by FFmpeg when Plume Suite's tools folder
(or PLUME_TOOLS_DIR) has it.
"""
import ctypes, hashlib, json, os, shutil, socket, struct, subprocess, sys, tempfile, time, zlib
from ctypes import wintypes as w

PARTS = ["clip", "chain", "watch", "shape", "page", "frame", "library", "tray", "settings", "first", "away", "quit", "held", "card", "lacks"]
SAFE = 0x08000000 | 0x00004000  # no console window, below normal priority
# (for the app and the games: below it, on a PC whose processor is full, a thread waits for half a minute, as it never does for a
# person: a clip was "not ready" after 15 s, and is in 2 at the usual one)
USUAL = 0x08000000

ok = fail = 0


def check(cond, what, *more):
    global ok, fail
    if cond:
        ok += 1
        print("  ok  ", what)
    else:
        fail += 1
        print("  FAIL", what, *more)
    return cond


# ---- the desktop nobody sees ----


def desktop_name():
    u = ctypes.WinDLL("user32", use_last_error=True)
    u.GetThreadDesktop.restype = w.HANDLE
    name, need = ctypes.create_unicode_buffer(256), w.DWORD()
    d = u.GetThreadDesktop(ctypes.WinDLL("kernel32").GetCurrentThreadId())
    u.GetUserObjectInformationW(w.HANDLE(d), 2, name, ctypes.sizeof(name), ctypes.byref(need))
    return name.value


def again_out_of_sight(limit):
    """Starts this script again on another desktop; ends what is left of it after `limit` seconds."""
    u, k = ctypes.WinDLL("user32", use_last_error=True), ctypes.WinDLL("kernel32", use_last_error=True)

    class Startup(ctypes.Structure):
        _fields_ = (
            [("cb", w.DWORD), ("r", w.LPWSTR), ("desk", w.LPWSTR), ("title", w.LPWSTR)]
            + [(n, w.DWORD) for n in ("x", "y", "xs", "ys", "xc", "yc", "fill", "flags")]
            + [("show", w.WORD), ("r2", w.WORD), ("r3", ctypes.c_void_p), ("i", w.HANDLE), ("o", w.HANDLE), ("e", w.HANDLE)]
        )

    class Process(ctypes.Structure):
        _fields_ = [("p", w.HANDLE), ("t", w.HANDLE), ("pid", w.DWORD), ("tid", w.DWORD)]

    import msvcrt

    name = "plume-replay-tests-%d" % os.getpid()
    u.CreateDesktopW.restype = k.CreateJobObjectW.restype = w.HANDLE
    if not u.CreateDesktopW(name, None, None, 0, 0x10000000, None):
        raise SystemExit("no other desktop: %d" % ctypes.get_last_error())
    log = tempfile.NamedTemporaryFile(prefix="plume-replay-e2e-", suffix=".log", delete=False)
    out, nothing = msvcrt.get_osfhandle(log.fileno()), open(os.devnull, "rb")
    none = msvcrt.get_osfhandle(nothing.fileno())
    os.set_handle_inheritable(out, True)
    os.set_handle_inheritable(none, True)
    s, p = Startup(), Process()
    s.cb, s.desk, s.flags, s.i, s.o, s.e = ctypes.sizeof(s), "winsta0\\" + name, 0x100, none, out, out
    env = dict(os.environ, PYTHONIOENCODING="utf-8", PYTHONUNBUFFERED="1")
    block = ctypes.create_unicode_buffer("".join("%s=%s\0" % e for e in env.items()) + "\0")
    line = ctypes.create_unicode_buffer(subprocess.list2cmdline([sys.executable, *sys.argv]))
    # (one job: whatever the tests start ends with it)
    job = k.CreateJobObjectW(None, None)
    if not k.CreateProcessW(None, line, None, None, True, 0x08000404, block, None, ctypes.byref(s), ctypes.byref(p)):
        raise SystemExit("not started: %d" % ctypes.get_last_error())
    k.AssignProcessToJobObject(w.HANDLE(job), w.HANDLE(p.p))
    k.ResumeThread(w.HANDLE(p.t))
    late = k.WaitForSingleObject(w.HANDLE(p.p), int(limit * 1000))
    code = w.DWORD()
    k.GetExitCodeProcess(w.HANDLE(p.p), ctypes.byref(code))
    k.TerminateJobObject(w.HANDLE(job), 1)
    log.close()
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    print(open(log.name, encoding="utf-8", errors="replace").read())
    try:
        os.remove(log.name)
    except OSError:  # (a program that is still ending holds it)
        pass
    if late:
        print("ended after", limit, "seconds")
    return 1 if late else code.value


# ---- the app ----


class App:
    def __init__(self, name, settings=None, asked=True, keep=False, args=(), env=None):
        self.dir = os.path.join(tempfile.gettempdir(), "plume-replay-e2e-" + name)
        if not keep:
            shutil.rmtree(self.dir, ignore_errors=True)
        os.makedirs(os.path.join(self.dir, "data"), exist_ok=True)
        self.port = 42000 + zlib.crc32(name.encode()) % 9000
        if not keep:
            s = {"asked": asked, "lang": "en", "theme": "dark", "length": 15}
            s.update(settings or {})
            json.dump(s, open(os.path.join(self.dir, "data", "settings.json"), "w", encoding="utf-8"))
        e = {k: v for k, v in os.environ.items() if not k.startswith("PLUME_REPLAY")}
        e.update({
            "PLUME_REPLAY_DIR": self.dir, "PLUME_REPLAY_TEST_PORT": str(self.port), "PLUME_REPLAY_NOACTIVATE": "1",
            "PLUME_REPLAY_KEYS": "none", "PLUME_REPLAY_SILENT": "1", "PLUME_REPLAY_CLIPBOARD": "off",
            "PLUME_REPLAY_TRAY": "off", "PLUME_REPLAY_WATCH": "off", "PLUME_REPLAY_FAKE_AUDIO": "1",
            "PLUME_REPLAY_RUN_KEY": "Software\\PlumeReplayTest\\Run-e2e-" + name,
            "PLUME_SUITE_LANG": "en", "PLUME_SUITE_THEME": "dark", "PLUME_SUITE_SCALE": "1",
            "PLUME_SUITE_ACCENT": "default", "PLUME_SUITE_GLASS": "0",
        })
        e.update(env or {})
        self.p = subprocess.Popen([EXE, *args], env=e, stdout=sys.stdout, stderr=sys.stderr, creationflags=USUAL)
        end = time.time() + 20
        while True:
            try:
                self.s = socket.create_connection(("127.0.0.1", self.port), 1)
                break
            except OSError:
                if self.p.poll() is not None:
                    raise SystemExit("the app ended at once: %s" % self.p.returncode)
                assert time.time() < end, "the app does not answer"
                time.sleep(0.1)
        self.s.settimeout(40)
        self.f = self.s.makefile("rw", encoding="utf-8", newline="\n")
        time.sleep(0.3)

    def __enter__(self):
        return self

    def __exit__(self, *_):
        if self.p.poll() is None:
            try:
                self.cmd("ask", args=["--quit"])
            except (OSError, ValueError):
                pass
        try:
            self.p.wait(15)
        except subprocess.TimeoutExpired:
            self.p.kill()
            check(False, "the app ends when it is asked to")

    def cmd(self, cmd, **kw):
        self.f.write(json.dumps(dict(kw, cmd=cmd)) + "\n")
        self.f.flush()
        r = json.loads(self.f.readline())
        assert not (isinstance(r, dict) and "error" in r), (cmd, kw, r)
        return r

    def state(self):
        return self.cmd("state")

    def live(self):
        return self.state()["live"]

    def this(self):
        return self.state()["this"]

    def hits(self):
        return {h["id"]: h["rect"] for h in self.cmd("hits")}

    def click(self, id, **kw):
        # (what has just opened has places to click once it is drawn: a full processor may take its time)
        end = time.time() + 5
        while True:
            try:
                return self.cmd("click", id=id, **kw)
            except AssertionError:
                if time.time() > end or any(h["id"] == id for h in self.cmd("hits")):
                    raise
                time.sleep(0.05)

    def key(self, vk, **kw):
        return self.cmd("key", vk=vk, **kw)

    def wait(self, good, secs=15, every=0.05):
        end = time.time() + secs
        while True:
            s = self.state()
            if good(s):
                return s
            assert time.time() < end, "waited in vain: " + json.dumps(s)[:1500]
            time.sleep(every)

    def shot(self, name):
        if not SHOTS:
            return
        file = os.path.join(SHOTS, name + ".png")
        if os.path.exists(file):
            os.remove(file)
        self.cmd("shot", file=file)
        end = time.time() + 5
        while not os.path.exists(file) and time.time() < end:
            time.sleep(0.05)

    def game(self, name="Test: the Game", secs=3.0, pid=1, **more):
        """The made-up game comes in front, and is kept for that long."""
        self.cmd("seen", what="game", name=name, exe="test.exe", pid=pid, **more)
        self.wait(lambda s: s["live"]["state"] == "Ready", 20)
        time.sleep(secs)

    def clip(self):
        """The key is pressed: the new clip."""
        n = {c["id"] for c in self.state()["clips"]}
        self.cmd("press")
        s = self.wait(lambda s: {c["id"] for c in s["clips"]} - n, 15)
        return next(c for c in s["clips"] if c["id"] not in n)


# ---- the files ----


def boxes(b, at=0, end=None):
    end = len(b) if end is None else end
    while at + 8 <= end:
        n, kind = struct.unpack(">I4s", b[at : at + 8])
        head = 8
        if n == 1:
            n, head = struct.unpack(">Q", b[at + 8 : at + 16])[0], 16
        n = n or end - at
        yield kind.decode("latin-1"), at + head, at + n
        at += n


def inside(b, path, at=0, end=None):
    """All the boxes at this path ("moov/trak/mdia")."""
    first, _, rest = path.partition("/")
    for k, a, z in boxes(b, at, end):
        if k == first:
            if rest:
                yield from inside(b, rest, a, z)
            else:
                yield a, z


def facts(file):
    """What a clip's file says of itself, read here without the app's code."""
    b = open(file, "rb").read()
    top = [k for k, _, _ in boxes(b)]
    out = {"top": top, "whole": sum(z - a for _, a, z in boxes(b)) <= len(b), "bytes": len(b), "tracks": {}}
    for a, z in inside(b, "moov/trak"):
        kind = b[next(inside(b, "mdia/hdlr", a, z))[0] + 8 :][:4].decode("latin-1")
        h = next(inside(b, "mdia/mdhd", a, z))[0]
        scale = struct.unpack(">I", b[h + 20 : h + 24] if b[h] == 1 else b[h + 12 : h + 16])[0]
        t = next(inside(b, "mdia/minf/stbl/stts", a, z))[0]
        n = struct.unpack(">I", b[t + 4 : t + 8])[0]
        runs = [struct.unpack(">II", b[t + 8 + 8 * i : t + 16 + 8 * i]) for i in range(n)]
        track = {"count": sum(c for c, _ in runs), "secs": sum(c * d for c, d in runs) / scale}
        if kind == "vide":
            e = next(inside(b, "mdia/minf/stbl/stsd", a, z))[0] + 8
            track["size"] = struct.unpack(">HH", b[e + 32 : e + 36])
        out["tracks"][kind] = track
    return out


def ffmpeg():
    """FFmpeg's program, or None when there is none here."""
    tools = os.environ.get("PLUME_TOOLS_DIR") or os.path.join(os.environ["LOCALAPPDATA"], "Plume", "tools")
    p = os.path.join(tools, "ffmpeg.exe")
    return p if os.path.isfile(p) else None


def decodes(file):
    """FFmpeg reads it whole without a word (True too when there is no FFmpeg here)."""
    if not ffmpeg():
        return True
    r = subprocess.run([ffmpeg(), "-v", "error", "-xerror", "-i", file, "-f", "null", "-"], capture_output=True, text=True, creationflags=SAFE)
    return r.returncode == 0 and not r.stderr.strip()


def sound_of(f):
    return f["tracks"].get("soun", {"secs": 0.0, "count": 0})


def digest(file):
    return hashlib.sha256(open(file, "rb").read()).hexdigest()


# ---- the parts ----


def part_clip():
    """A game, the key, a clip."""
    with App("clip") as a:
        l = a.live()
        check(l["state"] == "Waiting" and not l["engine"], "nothing is captured without a game", l)
        a.game(secs=5)
        l = a.live()
        check(l["words"] == "Ready: Test: the Game", "ready, and it says for which game", l["words"])
        c = a.clip()
        name = os.path.basename(c["path"])
        check(os.path.basename(os.path.dirname(c["path"])) == "Test the Game" and name.startswith("Test the Game 20"), "in the folder of its game", c["path"])
        f = facts(c["path"])
        v, s = f["tracks"]["vide"], sound_of(f)
        check(f["top"][0] == "ftyp" and f["top"].index("moov") < f["top"].index("mdat") and f["whole"], "a whole MP4 that starts at once", f["top"])
        check(4 < v["secs"] < 9 and v["size"] == (1920, 1080), "its length and its size", v)
        check(abs(v["secs"] - s["secs"]) < 0.12, "picture and sound end together", v["secs"], s["secs"])
        check(v["count"] > 0.9 * 60 * v["secs"], "no picture is missing", v)
        check(decodes(c["path"]), "FFmpeg reads it whole")
        s = a.wait(lambda s: s["clips"][0]["secs"] > 0, 10)
        check(abs(s["clips"][0]["secs"] - v["secs"]) < 0.1 and (s["clips"][0]["w"], s["clips"][0]["h"]) == (1920, 1080), "the list knows its length and its size", s["clips"][0])
        time.sleep(1.1)
        d = a.clip()
        check(d["path"] != c["path"] and digest(c["path"]) and len(a.state()["clips"]) == 2, "another press, another clip")
        a.cmd("press")
        a.cmd("press")
        time.sleep(1.5)
        check(len(a.state()["clips"]) <= 3, "a key pressed twice in a row saves one clip")
        # the game goes: its end can still be saved, then the memory is given back
        a.cmd("seen", what="gone")
        l = a.live()
        check(l["state"] == "Over" and l["held"] > 3, "the game is closed, its end is still there", l)
        n = len(a.state()["clips"])
        a.clip()
        check(len(a.state()["clips"]) == n + 1, "saved after the game is closed")
    with App("clip-empty") as a:
        a.cmd("press")
        s = a.state()
        check(not s["clips"] and "Nothing to save" in (s["words"] or ""), "without a game the key says why", s["words"])
    with App("clip-ask") as a:
        a.cmd("seen", what="unknown", name="Some Program", exe="some.exe")
        check(a.live()["state"] == 'Ask("Some Program")' and not a.live()["engine"], "an unknown program is asked about, not captured", a.live())
        a.cmd("press")
        s = a.wait(lambda s: s["live"]["state"] == "Ready", 20)
        check(s["set"]["games"][0]["exe"] == "some.exe" and s["set"]["games"][0]["take"] and not s["clips"], "the key says yes")
        check(s["chimes"] == [0, 0], "and it is not the sound of a saved clip", s["chimes"])
    # a game that holds the whole screen: no words can be seen over it, so nothing counts as asked
    with App("clip-ask-full", env={"PLUME_REPLAY_EXCLUSIVE": "1"}) as a:
        a.cmd("seen", what="unknown", name="Some Program", exe="some.exe")
        s = a.state()
        check(s["live"]["state"] == 'Ask("Some Program")' and not s["set"]["met"], "a question nobody can see is not asked", s["set"]["met"])
        a.cmd("press")
        s = a.wait(lambda s: s["live"]["state"] == "Ready", 20)
        check(s["set"]["games"][0]["take"] and s["chimes"] == [0, 1], "the key says yes, and the sound that no clip was saved", s["chimes"])
    # no key is chosen: there is nothing to press, so nothing is said over the screen, and it does not count as asked
    with App("clip-ask-no-key", {"key_save": ""}) as a:
        a.cmd("seen", what="unknown", name="Some Program", exe="some.exe")
        s = a.state()
        check(s["live"]["state"] == 'Ask("Some Program")' and not s["set"]["met"] and not s["toast"], "without a key, only the window asks", s["set"]["met"], s["toast"])
        a.cmd("seen", what="gone")
        a.cmd("set", key="key_save", value="F9")
        a.cmd("seen", what="unknown", name="Some Program", exe="some.exe")
        s = a.state()
        check((s["toast"] or {}).get("title") == "Is Some Program a game?" and s["set"]["met"] == ["some.exe"], "once there is one, it is asked over the screen", s["set"]["met"], s["toast"])


def hidden_window(pid, mark="PlumeReplayWindow"):
    """The app's window, seen or not, by the mark a second launch looks for."""
    u = ctypes.WinDLL("user32")
    u.GetPropW.restype = w.HANDLE
    found = []

    @ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    def each(h, _):
        p = w.DWORD()
        u.GetWindowThreadProcessId(w.HWND(h), ctypes.byref(p))
        if p.value == pid and u.GetPropW(w.HWND(h), mark):
            found.append(h)
        return True

    u.EnumWindows(each, 0)
    return found[0]


def part_chain():
    """Every way to save, from outside to the file: the key as Windows gives it, another launch, the icon, the button."""
    with App("chain", args=["--background"]) as a:
        a.game(secs=19)
        u, win = ctypes.WinDLL("user32"), hidden_window(a.p.pid)
        env = {k: v for k, v in os.environ.items() if not k.startswith("PLUME_REPLAY")}
        env.update(PLUME_REPLAY_DIR=a.dir, PLUME_REPLAY_NOACTIVATE="1")

        def launch(*args):
            """The program started again, as a shortcut does: it hands what it is asked to the one that runs, and ends."""
            return subprocess.run([EXE, *args], env=env, creationflags=USUAL, timeout=20).returncode

        def saves(what, do):
            n = {c["id"] for c in a.state()["clips"]}
            do()
            s = a.wait(lambda s: {c["id"] for c in s["clips"]} - n and not s["live"]["saving"], 15)
            new = [c for c in s["clips"] if c["id"] not in n]
            v = facts(new[0]["path"])["tracks"]["vide"]
            check(len(new) == 1 and 15 <= v["secs"] < 16.1 and v["count"] > 0.9 * 60 * v["secs"] and decodes(new[0]["path"]), what + ": the last 15 seconds are a clip", v)
            time.sleep(1.1)

        saves("the key, as Windows gives it", lambda: u.PostMessageW(w.HWND(win), 0x312, 1, 0))
        saves("the key while Shift is held", lambda: u.PostMessageW(w.HWND(win), 0x312, 2, 0))
        saves("another launch with --save", lambda: check(launch("--save") == 0, "it ends once it has handed what it was asked"))
        saves("the icon near the clock", lambda: a.cmd("tray", n=1))
        check(a.state()["chimes"] == [4, 0] and not a.state()["seen"], "each was heard, and no window came", a.state()["chimes"])
        launch("--background")
        check(not a.state()["seen"], "started with Windows a second time: nothing comes")
        launch()
        a.wait(lambda s: s["seen"], 5)
        saves("the button of the window", lambda: a.click("Save"))
        launch("--settings")
        check(a.state()["page"] == "Settings", "a launch with --settings", a.state()["page"])
        launch("--pause")
        s = a.wait(lambda s: s["live"]["state"] == "Off", 5)
        check(not s["set"]["on"] and not s["live"]["engine"], "--pause: nothing is kept")
        launch("--resume")
        a.wait(lambda s: s["live"]["state"] == "Waiting", 5)
        launch("--quit")
        a.p.wait(15)
        check(a.p.returncode == 0, "--quit ends it", a.p.returncode)
    left = [f for _, _, fs in os.walk(os.path.join(a.dir, "Videos")) for f in fs]
    check(len(left) == 5 and all(f.endswith(".mp4") for f in left), "five clips, and nothing else in their folder", left)
    check(launch("--save") == 0, "--save when nothing runs: it ends, and starts nothing")


def part_shape():
    """A desktop in 4:3 on a wide screen: the card widens everything on its way out, after what can be captured."""
    wide = {"PLUME_REPLAY_WIDER": "1.3333"}
    for name, more, set_, size in [("shape", wide, {}, (1920, 1080)), ("shape-way", {**wide, "PLUME_REPLAY_BLT": "1"}, {}, (1920, 1080)),
                                   ("shape-off", wide, {"stretch": False}, (1440, 1080)), ("shape-same", {}, {}, (1440, 1080))]:
        with App(name, set_, env=more) as a:
            a.game(secs=3, w=1440, h=1080)
            c = a.clip()["path"]
            v = facts(c)["tracks"]["vide"]
            check(v["size"] == size and decodes(c), "%s: the clip is %d x %d" % (name, *size), v)
            sides = edges(c)
            check(sides is None or min(sides) > 20, "%s: no black on its sides" % name, sides)


def edges(file):
    """How bright the left and the right side of a picture are (0 to 255). None: no FFmpeg here."""
    if not ffmpeg():
        return None
    r = subprocess.run([ffmpeg(), "-v", "error", "-i", file, "-frames:v", "1", "-vf", "scale=64:36", "-f", "rawvideo", "-pix_fmt", "gray", "-"], capture_output=True, creationflags=SAFE).stdout
    return [sum(r[y * 64 + x] for y in range(36)) / 36 for x in (0, 63)]


def part_page():
    """The page of a clip: played, cut, copied."""
    with App("page", {"player": 0, "small_mb": 10, "sharp": "best"}, env={"PLUME_REPLAY_BUSY": "1"}) as a:
        a.game(secs=9)
        c = a.clip()
        a.cmd("seen", what="gone")
        was = digest(c["path"])
        a.cmd("go", id=c["id"])
        s = a.wait(lambda s: s["this"]["ready"] and s["this"]["learnt"], 15)
        full = facts(c["path"])["tracks"]["vide"]["secs"]
        check(abs(s["this"]["secs"] - full) < 0.1, "the player knows its length", s["this"]["secs"], full)
        a.wait(lambda s: s["this"]["playing"] and s["this"]["at"] > 0.5, 5)
        check(True, "it plays by itself")
        a.shot("page")
        a.key(0x20)
        time.sleep(0.3)
        x = a.this()["at"]
        time.sleep(0.4)
        check(a.this()["at"] == x and not a.this()["playing"], "Space pauses")
        # a part: I and O
        a.key(0x24)
        a.key(0x27)
        a.key(0x27)
        time.sleep(0.3)
        a.key(0x49)
        a.key(0x27)
        a.key(0x27)
        a.key(0x27)
        time.sleep(0.3)
        a.key(0x4F)
        p = a.this()["part"]
        check(p and 0 <= p[0] <= 2.02 and 2.5 < p[1] - p[0] < 5, "a part is chosen with the keys", p)
        a.key(0x20)
        time.sleep(1.0)
        s = a.this()
        check(s["playing"] and p[0] <= s["at"] <= p[1], "the part alone is played", s["at"], p)
        a.shot("page-part")
        a.key(0x20)
        n = {k["id"] for k in a.state()["clips"]}
        a.key(0x0D)
        s = a.wait(lambda s: s["making"] is None and {k["id"] for k in s["clips"]} - n, 20)
        new = next(k for k in s["clips"] if k["id"] not in n)
        f = facts(new["path"])
        v = f["tracks"]["vide"]
        check(abs(v["secs"] - (p[1] - p[0])) < 0.05 and v["size"] == (1920, 1080), "the part is a new clip", v, p)
        check(abs(v["secs"] - sound_of(f)["secs"]) < 0.06, "its picture and its sound end together", v["secs"], sound_of(f)["secs"])
        check(decodes(new["path"]), "FFmpeg reads it whole")
        check(digest(c["path"]) == was, "the first clip is as it was")
        # copies
        a.key(0x43, ctrl=True)
        s = a.wait(lambda s: s["making"] is None and s["copied"], 20)
        check(len(s["copied"]) == 1 and abs(facts(s["copied"][0])["tracks"]["vide"]["secs"] - (p[1] - p[0])) < 0.05, "the part is copied", s["copied"])
        before = s["copied"]
        a.click("Btn(Small)")
        s = a.wait(lambda s: s["making"] is None and s["copied"] != before, 90)
        small = facts(s["copied"][0])
        long = small["tracks"]["vide"]["secs"]
        check(5_000_000 < small["bytes"] <= 10_000_000 and decodes(s["copied"][0]), "a copy under the limit, and not far from it", small["bytes"])
        check(abs(long - (p[1] - p[0])) < 0.05, "with all of the part", long, p)
        a.click("Btn(Phones)")
        a.shot("page-phones")
        a.click("Btn(PhonesSave)")
        n = {k["id"] for k in a.state()["clips"]}
        s = a.wait(lambda s: s["making"] is None and {k["id"] for k in s["clips"]} - n, 90)
        tall = next(k for k in s["clips"] if k["id"] not in n)
        tw, th = facts(tall["path"])["tracks"]["vide"]["size"]
        check(abs(tw / th - 9 / 16) < 0.01 and decodes(tall["path"]), "a tall clip for phones", (tw, th))
        check(digest(c["path"]) == was, "the first clip is still as it was")
        # a clip that another program holds as it is listed: its length is not known, and a copy of it is whole all the same
        a.cmd("go", to="Clips")
        time.sleep(2.5)
        path = os.path.join(os.path.dirname(c["path"]), "Held by another.mp4")
        shutil.copyfile(c["path"], path + ".part")
        os.rename(path + ".part", path)
        with held(path):
            a.cmd("clip", do="look")
            s = a.wait(lambda s: any(k["path"] == path for k in s["clips"]), 10)
            time.sleep(0.5)
            k = next(k for k in a.state()["clips"] if k["path"] == path)
            check(k["secs"] == 0 and k["size"] > 10_000_000, "a clip that cannot be opened yet: its length is not known", k)
        before = a.state()["copied"]
        a.click("Card(%d)" % k["id"], right=True)
        a.click("Menu:Copy under 10 MB")
        s = a.wait(lambda s: s["making"] is None and s["copied"] != before, 90)
        new = facts(s["copied"][0])
        check(next(q for q in s["clips"] if q["id"] == k["id"])["secs"] == 0, "(it is still not known)")
        check(abs(new["tracks"]["vide"]["secs"] - full) < 0.06 and 5_000_000 < new["bytes"] <= 10_000_000, "the copy under the limit is as long as the clip", new["tracks"]["vide"], full)
        # it is gone before the list knows
        os.remove(path)
        a.click("Card(%d)" % k["id"], right=True)
        a.click("Menu:Copy under 10 MB")
        s = a.state()
        check(s["words"] == "This clip is no longer there." and s["making"] is None, "one that is gone is not copied, and that is said", s["words"], s["making"])
        # trimmed: the part takes the place of the clip, that goes to the Recycle Bin (here: the folder "bin")
        a.cmd("go", id=c["id"])
        a.wait(lambda s: s["this"]["ready"] and s["this"]["learnt"], 15)
        a.key(0x46)
        a.key(0x20)
        a.key(0x24)
        a.key(0x27)
        a.key(0x27)
        time.sleep(0.3)
        a.key(0x49)
        for _ in range(3):
            a.key(0x27)
        time.sleep(0.3)
        a.key(0x4F)
        p = a.this()["part"]
        a.shot("page-trim")
        n = len(a.state()["clips"])
        a.click("Btn(Trim)")
        s = a.wait(lambda s: s["making"] is None and any(k["id"] == c["id"] and abs(k["secs"] - (p[1] - p[0])) < 0.05 for k in s["clips"]), 20)
        k = next(k for k in s["clips"] if k["id"] == c["id"])
        whole = os.path.join(os.path.dirname(c["path"]), "bin", os.path.basename(c["path"]))
        check(k["path"] == c["path"] and len(s["clips"]) == n and k["star"], "trimmed: the same clip, with its name and its star, and no other", k, len(s["clips"]), n)
        check(decodes(k["path"]) and abs(facts(k["path"])["tracks"]["vide"]["secs"] - (p[1] - p[0])) < 0.05, "its file is the part")
        check(os.path.exists(whole) and digest(whole) == was, "the whole clip is in the Recycle Bin, as it was")
        check(s["words"] == "Trimmed. The whole clip is in the Recycle Bin.", "and that is said", s["words"])
        s = a.wait(lambda s: s["this"]["ready"] and s["this"]["learnt"], 10)
        check(s["this"]["id"] == c["id"] and s["this"]["part"] is None and abs(s["this"]["secs"] - (p[1] - p[0])) < 0.1 and not s["this"]["playing"], "the page shows it whole, stopped as it was", s["this"])
        a.shot("page-trimmed")
        # once more, with the keys, while it plays
        a.key(0x24)
        a.key(0x27)
        time.sleep(0.3)
        a.key(0x49)
        a.key(0x20)
        p = a.this()["part"]
        if p:
            a.key(0x53, ctrl=True)
            s = a.wait(lambda s: s["making"] is None and any(k["id"] == c["id"] and abs(k["secs"] - (p[1] - p[0])) < 0.05 for k in s["clips"]), 20)
            s = a.wait(lambda s: s["this"]["playing"] and s["this"]["part"] is None, 10)
            check(s["this"]["id"] == c["id"], "Ctrl+S trims too, and it goes on playing")
        else:
            check(False, "a second part is chosen")


def part_watch():
    """Programs that really run: a game is found by itself, followed, and its clips saved. (Only the pictures are made up.)"""
    u = ctypes.WinDLL("user32")
    there = tempfile.mkdtemp(prefix="plume-replay-e2e-games-")
    env = {"PLUME_REPLAY_WATCH": "on", "PLUME_REPLAY_FRONT": "top", "PLUME_REPLAY_MADE_UP": "1"}
    begun = []

    def begin(name, secs=90):
        """A program of this name, with a window: its handle, and the program."""
        exe = os.path.join(there, name)
        if not os.path.exists(exe):
            shutil.copy(EXE, exe)
        p = subprocess.Popen([exe, "--game", str(secs), "1280", "720"], env=dict(os.environ, PLUME_GAME_SEEN="1"), stdout=subprocess.PIPE, text=True, creationflags=USUAL)
        begun.append(p)
        return int(p.stdout.readline().split()[1]), p

    def above(h):
        """Puts this window above all the others: Windows may not do it at the first asking, while the window comes back."""
        end, top = time.time() + 10, 0
        while top != h:
            assert time.time() < end, "the window does not come above the others"
            for after in (-1, -2):  # (above all, then as the others)
                u.SetWindowPos(w.HWND(h), w.HWND(after), 0, 0, 0, 0, 0x13)
            time.sleep(0.1)
            top = u.GetTopWindow(None) or 0
            while top and not u.IsWindowVisible(w.HWND(top)):
                top = u.GetWindow(w.HWND(top), 2) or 0

    def is_(state, name=None):
        return lambda s: s["live"]["state"] == state and (name is None or name in (s["live"]["words"] or ""))

    try:
        with App("watch", env=env) as a:
            time.sleep(1)
            check(a.live()["state"] == "Waiting", "no game yet", a.live())
            b = begin("chrome.exe")[1]
            time.sleep(3)
            check(a.live()["state"] == "Waiting" and not a.live()["engine"], "a browser is not a game", a.live())
            # (it would stay above the games that come back)
            b.kill()
            h, p = begin("cs2.exe")
            t = time.time()
            a.wait(is_("Ready", "Counter-Strike 2"), 15)
            check(time.time() - t < 6, "a game that starts is found by itself, and kept", time.time() - t)
            time.sleep(4)
            c = a.clip()
            f = facts(c["path"])
            check("Counter-Strike 2" in c["path"] and f["whole"] and f["tracks"]["vide"]["secs"] > 3 and decodes(c["path"]), "its clip is whole, in the folder of its name", c["path"], f)
            u.ShowWindow(w.HWND(h), 7)
            s = a.wait(lambda s: s["live"]["state"] != "Ready", 10)
            check(s["live"]["engine"], "in the taskbar, what is kept stays", s["live"])
            time.sleep(1.5)
            held = a.live()["held"]
            time.sleep(1.5)
            check(abs(a.live()["held"] - held) < 0.2, "and nothing more is kept", held, a.live()["held"])
            u.ShowWindow(w.HWND(h), 4)
            above(h)
            a.wait(is_("Ready", "Counter-Strike 2"), 10)
            check(True, "back, it goes on")
            h2, q = begin("RocketLeague.exe")
            a.wait(is_("Ready", "Rocket League"), 15)
            time.sleep(3)
            c = a.clip()
            check("Rocket League" in c["path"], "another game over it: the clip is the one in front's", c["path"])
            q.kill()
            s = a.wait(lambda s: "Rocket League" not in (s["live"]["words"] or "") or s["live"]["state"] == "Over", 15)
            check(True, "it crashes: that is seen", s["live"])
            a.wait(is_("Ready", "Counter-Strike 2"), 15)
            check(True, "and the one behind is kept again")
            time.sleep(3)
            # (its window closes, its program goes on)
            u.PostMessageW(w.HWND(h), 0x10, 0, 0)
            s = a.wait(is_("Over"), 15)
            n = len(s["clips"])
            c = a.clip()
            check("Counter-Strike 2" in c["path"] and decodes(c["path"]), "closed: its end can still be saved", c["path"])
            check(len(a.state()["clips"]) == n + 1 == 3, "three clips in all", len(a.state()["clips"]))
    finally:
        for p in begun:
            if p.poll() is None:
                p.kill()
        time.sleep(0.5)
        shutil.rmtree(there, ignore_errors=True)


def small_picture(file, at=None):
    """A picture file, or the picture of a clip that is seen at `at` seconds: made small, in plain numbers."""
    seek = [] if at is None else ["-ss", "%.6f" % max(at, 0)]
    r = subprocess.run([ffmpeg(), "-v", "error", *seek, "-i", file, "-frames:v", "1", "-vf", "scale=480:270:flags=area+accurate_rnd+full_chroma_int", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"], capture_output=True, creationflags=SAFE)
    return r.stdout


def far(a, b):
    """How different two pictures are, from 0 to 255."""
    return sum(abs(x - y) for x, y in zip(a, b)) / len(a) if a and len(a) == len(b) else 255


def part_frame():
    """One picture of a clip is copied: the very one that is seen, as large as the clip."""
    with App("frame", {"player": 0, "sharp": "best"}, env={"PLUME_REPLAY_BUSY": "1"}) as a:
        a.game(secs=5)
        c = a.clip()
        a.cmd("seen", what="gone")
        was, png = digest(c["path"]), os.path.join(a.dir, "data", "copied.png")

        def settled():
            """The time of the picture that is seen, once it is the one that was asked for."""
            if not times:
                time.sleep(1)
                return a.this()["at"]
            seen = lambda s: max(t for t in times if t < s["this"]["at"] + 0.0002)
            return a.wait(lambda s: s["this"]["shown"] is not None and abs(s["this"]["shown"] - seen(s)) < 0.002, 15)["this"]["shown"]

        def copied(do):
            if os.path.exists(png):
                os.remove(png)
            n = len(a.state()["asked"])
            do()
            s = a.wait(lambda s: len(s["asked"]) > n, 10)
            check(s["words"] == "Copied: paste it where you want." and not s["copied"], "it is said", s["words"])
            return struct.unpack(">II", open(png, "rb").read()[16:24])

        r = ffmpeg() and subprocess.run([ffmpeg(), "-i", c["path"], "-vf", "showinfo", "-an", "-f", "null", "-"], capture_output=True, text=True, creationflags=SAFE)
        times = [float(l.split("pts_time:")[1].split()[0]) for l in r.stderr.splitlines() if "pts_time:" in l] if r else []

        def right(at, what):
            if not ffmpeg():
                return
            # (the one that is seen is the last that has begun; FFmpeg gives the first from the time asked: asked a little early, it is it)
            p, n = small_picture(png), max(i for i, t in enumerate(times) if t < at + 0.0002)
            d = [far(p, small_picture(c["path"], t - 0.005)) for t in times[max(n - 1, 0) : n + 2]]
            check(d[1] < 4 and d[1] < min(d[:1] + d[2:]) / 4, what + ": the very picture that is seen, not the one before nor the next", at, d)

        a.cmd("go", id=c["id"])
        a.wait(lambda s: s["this"]["ready"] and s["this"]["learnt"] and s["this"]["playing"] and s["this"]["at"] > 0.3, 15)
        a.key(0x20)
        a.key(0x27)
        for _ in range(7):
            a.key(0xBE)
            time.sleep(0.15)
        at = settled()
        size = copied(lambda: a.key(0x43, ctrl=True, shift=True))
        check(size == (1920, 1080), "as large as the clip", size)
        right(at, "with the keys")
        a.key(0x23)
        at = settled()
        a.click("Stage", right=True)
        a.shot("frame-menu")
        copied(lambda: a.click("Menu:Copy this frame"))
        right(at, "from the menu, at the end of the clip")
        # while it plays, in full screen
        a.key(0x24)
        a.key(0x7A)
        a.key(0x20)
        time.sleep(0.6)
        copied(lambda: a.key(0x43, ctrl=True, shift=True))
        check(a.this()["playing"], "it goes on playing")
        a.key(0x1B)
        check(digest(c["path"]) == was, "the clip is as it was")
        # the clip goes just before
        a.key(0x20)
        time.sleep(0.3)
        n = len(a.state()["asked"])
        os.remove(c["path"])
        a.key(0x43, ctrl=True, shift=True)
        s = a.wait(lambda s: s["words"] == "This clip is no longer there.", 10)
        check(len(s["asked"]) == n, "a clip that is gone: it is said, and nothing is copied", s["asked"])


class held:
    """A file nobody else can open meanwhile."""

    def __init__(self, path):
        k = ctypes.WinDLL("kernel32", use_last_error=True)
        k.CreateFileW.restype = w.HANDLE
        self.h = k.CreateFileW(path, 0x80000000, 0, None, 3, 0, None)
        assert self.h != ctypes.c_void_p(-1).value, ctypes.get_last_error()

    def __enter__(self):
        return self

    def __exit__(self, *_):
        ctypes.WinDLL("kernel32").CloseHandle(w.HANDLE(self.h))


def part_tray():
    """The menu of the icon near the clock, while the window is closed: the last clip, the folder of the clips."""
    line = lambda a, n: next(l for l in a.cmd("menu") if l["id"] == n)
    toast = lambda s: (s["toast"] or {}).get("words")
    with App("tray", env={"PLUME_REPLAY_SLOW": "2"}) as a:
        check(line(a, 2)["off"], "no clip yet: there is none to copy")
        a.game(secs=2)
        c = a.clip()
        a.cmd("seen", what="gone")
        a.cmd("tray", n=2)
        check(not line(a, 2)["off"] and a.state()["copied"] == [c["path"]], "the last clip is copied")
        # another folder: that clip is no longer in the list
        other = os.path.join(a.dir, "Other clips")
        a.cmd("set", key="folder", value=other)
        a.wait(lambda s: s["library"]["ready"], 10)
        check(line(a, 2)["off"], "another folder is chosen: that clip is not offered any more", line(a, 2))
        time.sleep(1.1)
        d = a.clip()
        a.cmd("tray", n=2)
        check(d["path"].startswith(other) and not line(a, 2)["off"] and a.state()["copied"] == [d["path"]], "the next clip is", a.state()["copied"])
        # the window is closed: what cannot be done is said over the screen
        ctypes.WinDLL("user32").PostMessageW(w.HWND(main_window(a.p.pid)), 0x10, 0, 0)
        a.wait(lambda s: not s["seen"], 10)
        os.rename(d["path"], os.path.join(a.dir, "moved.mp4"))
        a.cmd("tray", n=2)
        s = a.state()
        check(toast(s) == "This clip is no longer there." and s["toast"]["kind"] == "Failed" and not s["seen"], "the clip is gone: it is said over the screen", s["toast"])
        s = a.wait(lambda s: not s["clips"], 10)
        check(line(a, 2)["off"], "and it is not offered any more", line(a, 2))
        # the folder of the clips: made if it is not there, and never waited for
        new = os.path.join(a.dir, "Not yet")
        a.cmd("set", key="folder", value=new)
        start = time.time()
        a.cmd("tray", n=5)
        check(time.time() - start < 1 and "folder " + new in a.state()["asked"], "the folder is asked for, and the window does not wait", "%.1f s" % (time.time() - start), a.state()["asked"])
        end = time.time() + 10
        while not os.path.isdir(new) and time.time() < end:
            time.sleep(0.1)
        time.sleep(0.5)
        check(os.path.isdir(new) and toast(a.state()) == "This clip is no longer there.", "it is made, and nothing more is said", a.state()["toast"])
        free = next(x for x in "QRSTUVWXYZ" if not os.path.exists(x + ":\\"))
        a.cmd("set", key="folder", value=free + ":\\Clips")
        a.cmd("tray", n=5)
        s = a.wait(lambda s: toast(s) == "The folder of the clips cannot be opened.", 10)
        check(s["words"] == toast(s) and not s["seen"], "a folder that cannot be opened: it is said over the screen", s["words"])
        a.cmd("ask", args=[])
        a.wait(lambda s: s["seen"], 5)
        was = s["toast"]
        a.cmd("go", to="Settings")
        a.cmd("tray", n=2)
        a.cmd("tray", n=5)
        time.sleep(3)
        check(a.state()["words"] == "The folder of the clips cannot be opened." and a.state()["toast"] == was, "the window is seen: it alone says it", a.state()["toast"])


def part_library():
    """The list: names, favourites, the Recycle Bin, files that change outside."""
    with App("library") as a:
        a.game(secs=2)
        c = a.clip()
        time.sleep(1.1)
        d = a.clip()
        a.cmd("seen", what="gone")
        get = lambda id: next((k for k in a.state()["clips"] if k["id"] == id), None)
        check([k["id"] for k in a.state()["clips"]] == [d["id"], c["id"]], "the newest comes first")
        a.cmd("clip", do="rename", ids=[c["id"]], title="An ace")
        k = get(c["id"])
        check(k["title"] == "An ace" and os.path.isfile(k["path"]) and not os.path.exists(c["path"]), "renamed, its file too", k)
        check(a.cmd("clip", do="rename", ids=[c["id"]], title="  ")["refused"] == "Empty", "an empty name is refused")
        a.cmd("clip", do="star", ids=[c["id"]])
        check(get(c["id"])["star"], "a favourite")
        a.cmd("clip", do="copy", ids=[c["id"], d["id"]])
        check(sorted(a.state()["copied"]) == sorted([get(c["id"])["path"], d["path"]]), "two files copied", a.state()["copied"])
        # a file moved by the person, in Explorer
        to = os.path.join(os.path.dirname(d["path"]), "Moved by hand.mp4")
        os.rename(d["path"], to)
        a.cmd("clip", do="look")
        a.wait(lambda s: any(k["path"] == to for k in s["clips"]), 10)
        check(get(d["id"])["path"] == to, "a file renamed outside is the same clip")
        a.shot("library")
        a.cmd("clip", do="bin", ids=[d["id"]])
        a.wait(lambda s: all(k["id"] != d["id"] for k in s["clips"]), 10)
        check(not os.path.exists(to), "in the Recycle Bin (here, a folder)")
        kept = get(c["id"])["path"]
    with App("library", keep=True) as a:
        # (the list as it was known is shown at once, then the folder is read: the clip of the bin goes at that moment)
        s = a.wait(lambda s: s["library"]["ready"] and len(s["clips"]) == 1, 15)
        check(len(s["clips"]) == 1 and s["clips"][0]["path"] == kept and s["clips"][0]["star"] and s["clips"][0]["title"] == "An ace", "all is there at the next start", s["clips"])


def part_settings():
    """The settings, while a game is kept."""
    with App("settings") as a:
        a.game(secs=6)
        a.cmd("go", to="Settings")
        time.sleep(0.3)
        a.shot("settings")
        a.click("Length(1)")
        time.sleep(0.5)
        l = a.live()
        check(a.state()["set"]["length"] == 30 and l["held"] > 5, "a longer clip loses nothing of what is kept", l["held"])
        a.click("Fps(0)")
        a.wait(lambda s: s["live"]["state"] == "Ready", 20)
        time.sleep(3)
        c = a.clip()
        v = facts(c["path"])["tracks"]["vide"]
        check(0.85 * 30 < v["count"] / v["secs"] < 1.1 * 30, "30 pictures a second", v)
        a.click("Sound(2)")
        a.wait(lambda s: s["live"]["state"] == "Ready", 20)
        time.sleep(2)
        time.sleep(0.2)
        c = a.clip()
        check("soun" not in facts(c["path"])["tracks"] and decodes(c["path"]), "no sound when none is wanted")
        a.click("Key")
        a.key(0x79, alt=True, ctrl=True)
        check(a.state()["set"]["key_save"] == "Ctrl+Alt+F10", "another key", a.state()["set"]["key_save"])
        # a folder that is on no disk: the clip is made all the same
        free = next(x for x in "QRSTUVWXYZ" if not os.path.exists(x + ":\\"))
        a.cmd("set", key="folder", value=free + ":\\Clips")
        time.sleep(1.1)
        a.cmd("press")
        s = a.wait(lambda s: s["live"]["last"] and "cannot be reached" in (s["words"] or ""), 15)
        last = next(k for k in s["clips"] if k["id"] == s["live"]["last"])
        check(last["path"].startswith(a.dir) and os.path.isfile(last["path"]), "a folder that is gone: the clip is in the usual one", last["path"])
        a.click("On")
        l = a.live()
        check(l["state"] == "Off" and not l["engine"] and l["held"] == 0, "turned off: nothing is kept", l)
        saved = json.load(open(os.path.join(a.dir, "data", "settings.json"), encoding="utf-8"))
        check(saved["length"] == 30 and saved["fps"] == 30 and saved["sound"] == "none" and not saved["on"], "all is saved", saved)


def part_first():
    """The first start, and its trial."""
    with App("first", asked=False) as a:
        a.cmd("seen", what="game", name="Test: the Game", exe="test.exe")
        time.sleep(0.5)
        s = a.state()
        check(s["page"] == "First" and s["live"]["state"] == "Off" and not s["live"]["engine"], "nothing is captured before the person agrees", s["live"])
        a.shot("first")
        a.click("Try")
        check(a.live()["trying"], "the trial goes")
        s = a.wait(lambda s: s["page"].startswith("Clip("), 25)
        check("All works" in (s["words"] or ""), "its clip is shown", s["words"])
        a.cmd("go", to="Clips")
        check(a.state()["page"] == "First", "back to the first page, not over yet")
        a.click("Start")
        s = a.state()
        check(s["page"] == "Clips" and s["set"]["asked"], "started")
        a.game(secs=1)


def memory(pid, here=False):
    """Private bytes of a process, in MB; `here`: those that are in the PC's memory now, as the Task Manager says (Windows 11)."""

    class Counters(ctypes.Structure):
        _fields_ = [("cb", w.DWORD), ("faults", w.DWORD)] + [(n, ctypes.c_size_t) for n in ("pw", "ws", "qpp", "qp", "qpn", "qn", "pf", "ppf", "private", "here")] + [("shared", ctypes.c_uint64)]

    k = ctypes.WinDLL("kernel32")
    k.OpenProcess.restype = w.HANDLE
    h = k.OpenProcess(0x1000, False, pid)
    c = Counters(cb=ctypes.sizeof(Counters))
    k.K32GetProcessMemoryInfo(w.HANDLE(h), ctypes.byref(c), c.cb)
    k.CloseHandle(w.HANDLE(h))
    return (c.here if here else c.private) / 1e6


def part_away():
    """The window is closed: the app goes on near the clock, with little."""
    with App("away", args=["--background"]) as a:
        time.sleep(1)
        put = memory(a.p.pid)
        check(not a.state()["seen"] and put < 15, "started with Windows: no window, and next to no memory", "%.0f MB" % put)
    with App("away") as a:
        a.wait(lambda s: s["library"]["ready"], 10)
        shown = memory(a.p.pid, here=True)
        win = main_window(a.p.pid)
        ctypes.WinDLL("user32").PostMessageW(w.HWND(win), 0x10, 0, 0)
        a.wait(lambda s: not s["seen"], 10)
        time.sleep(1)
        put = memory(a.p.pid, here=True)
        check(a.p.poll() is None, "closing the window does not end the app")
        check(put < 20, "its window closed, it gives its memory back", "%.0f then %.0f MB" % (shown, put))
        print("       %.0f MB with its window, %.0f MB near the clock" % (shown, put))
        a.game(secs=3)
        # nothing is written while a game is kept
        before = {os.path.join(r, f) for r, _, fs in os.walk(a.dir) for f in fs}
        time.sleep(2)
        check({os.path.join(r, f) for r, _, fs in os.walk(a.dir) for f in fs} == before, "no file is written while a game is kept")
        a.clip()
        check(not a.state()["seen"], "a clip is saved without its window")
        a.cmd("seen", what="hidden")
        s = a.wait(lambda s: s["live"]["paused"], 12)
        check(s["live"]["state"] == "Away", "the game in the taskbar: nothing is captured", s["live"]["state"])
        a.cmd("seen", what="game", name="Test: the Game", exe="test.exe")
        a.wait(lambda s: s["live"]["state"] == "Ready" and not s["live"]["paused"], 12)
        check(True, "and again when it comes back")
        kept = memory(a.p.pid, here=True)
        a.cmd("ask", args=["--pause"])
        a.wait(lambda s: s["live"]["state"] == "Off", 12)
        time.sleep(2)
        after = memory(a.p.pid, here=True)
        check(after < 25, "turned off after a game, it gives its memory back too", "%.0f then %.0f MB" % (kept, after))
        print("       %.0f MB with a game, %.0f MB after it" % (kept, after))
        a.cmd("ask", args=[])
        a.wait(lambda s: s["seen"], 5)
        a.shot("back")
        check(a.state()["page"] == "Clips", "its window comes back")


def main_window(pid):
    u = ctypes.WinDLL("user32")
    found = []

    @ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    def each(h, _):
        p, r = w.DWORD(), w.RECT()
        u.GetWindowThreadProcessId(w.HWND(h), ctypes.byref(p))
        if p.value == pid and u.IsWindowVisible(w.HWND(h)):
            u.GetWindowRect(w.HWND(h), ctypes.byref(r))
            found.append(((r.right - r.left) * (r.bottom - r.top), h))
        return True

    u.EnumWindows(each, 0)
    return max(found)[1]


def zoom():
    """What Windows enlarges everything by on the main screen (1.25: 125 %): places on the screen are kept in its real points."""
    g, u = ctypes.WinDLL("gdi32"), ctypes.WinDLL("user32")
    u.GetDC.restype = w.HANDLE
    dc = w.HANDLE(u.GetDC(None))
    k = g.GetDeviceCaps(dc, 118) / g.GetDeviceCaps(dc, 8)
    u.ReleaseDC(None, dc)
    return k


def part_quit():
    """It is quit while a clip is being written, then while a name is typed: nothing is lost."""
    a = App("quit", {"length": 30, "sharp": "best"})
    a.game(secs=8)
    a.cmd("press")
    a.cmd("ask", args=["--quit"])
    a.p.wait(20)
    files = [os.path.join(r, f) for r, _, fs in os.walk(os.path.join(a.dir, "Videos")) for f in fs]
    if check(len(files) == 1 and files[0].endswith(".mp4"), "the clip is there, and nothing else", files):
        f = facts(files[0])
        check(f["whole"] and f["tracks"]["vide"]["secs"] > 6 and decodes(files[0]), "and it is whole", f)
    # (the window at another size, and a name that is being typed)
    a = App("quit", keep=True)
    c = a.wait(lambda s: s["library"]["ready"] and s["clips"], 10)["clips"][0]
    a.cmd("size", w=930, h=670)
    a.cmd("go", id=c["id"])
    a.wait(lambda s: s["this"]["ready"], 15)
    a.click("Title")
    a.wait(lambda s: s["field"], 5)
    a.cmd("type", text="Typed and left")
    a.cmd("ask", args=["--quit"])
    a.p.wait(20)
    win = json.load(open(os.path.join(a.dir, "data", "settings.json"), encoding="utf-8"))["win"]
    check(win and all(abs(a - b * zoom()) < 2 for a, b in zip(win[2:4], (930, 670))), "the window's place is kept", win, zoom())
    files = [f for _, _, fs in os.walk(os.path.join(a.dir, "Videos")) for f in fs]
    check(len(files) == 1 and "Typed and left" in files[0], "a name being typed is kept", files)


def part_held():
    """Windows' capture stops answering: the game is taken from its screen, and the app never waits for it."""
    here = lambda a: a.cmd("seen", what="game", name="Test: the Game", exe="test.exe")
    with App("held", env={"PLUME_REPLAY_HELD": "100"}) as a:
        start = time.time()
        here(a)
        time.sleep(2)
        check(a.live()["state"] == "Starting", "nothing comes: it does not say that it is ready", a.live()["state"])
        a.wait(lambda s: s["live"]["state"] == "Ready", 40)
        print("       taken from its screen after %.0f s" % (time.time() - start))
        time.sleep(3)
        check(decodes(a.clip()["path"]), "a clip is saved")
        a.cmd("seen", what="gone")
        start = time.time()
        here(a)
        a.wait(lambda s: s["live"]["state"] == "Ready", 40)
        check(time.time() - start < 6, "the next game does not wait for it again", "%.0f s" % (time.time() - start))
        start = time.time()
        a.cmd("ask", args=["--quit"])
        a.p.wait(15)
        check(time.time() - start < 6, "it ends at once", "%.0f s" % (time.time() - start))
    with App("held-all", env={"PLUME_REPLAY_HELD": "100!"}) as a:
        start = time.time()
        here(a)
        s = a.wait(lambda s: s["live"]["state"].startswith("Wrong"), 70)
        check(s["live"]["state"] == "Wrong(NoPicture)", "when nothing answers, it is said", s["live"]["state"])
        print("       said after %.0f s" % (time.time() - start))
        start = time.time()
        a.cmd("ask", args=["--quit"])
        a.p.wait(15)
        check(time.time() - start < 6, "and it still ends at once", "%.0f s" % (time.time() - start))


def part_card():
    """The graphics card stopped answering because of this program (made up): once, then twice."""
    with App("card", env={"PLUME_REPLAY_FALLS": "1"}) as a:
        a.game(secs=3)
        f = a.clip()["path"]
        check(decodes(f) and facts(f)["tracks"]["vide"]["size"] == (1920, 1080), "after once, the pictures go another way")
    with App("card-twice", env={"PLUME_REPLAY_FALLS": "2"}) as a:
        a.cmd("seen", what="game", name="Test: the Game", exe="test.exe")
        s = a.wait(lambda s: s["live"]["state"].startswith("Wrong"), 15)
        check(s["live"]["state"] == "Wrong(NoEncoder)", "after twice, it is said and nothing more is asked of the card", s["live"]["state"])


def part_lacks():
    """What a clip may lack is said at once, over the game; and what goes wrong once is done again."""
    title = lambda s: (s["toast"] or {}).get("title")
    # a game that no longer gives pictures, then one that gives black ones
    for name, env, state, words in [
        ("still", {"PLUME_REPLAY_STILL": "120"}, "Wrong(NoPicture)", "The game gives no picture"),
        ("black", {"PLUME_REPLAY_BLACK": "1"}, "Wrong(Black)", "The picture of the game is black"),
    ]:
        with App("lacks-" + name, {"toast": True}, env=dict(env, PLUME_REPLAY_FILLS="1")) as a:
            start = time.time()
            a.game(secs=3)
            a.clip()
            s = a.state()
            check(s["chimes"] == [1, 0] and s["toast"]["kind"] == "Saved", name + ": nothing is said too early", s["chimes"], s["toast"])
            s = a.wait(lambda s: s["live"]["state"] == state, 45)
            check(15 < time.time() - start < 40 and title(s) == words, name + ": said over the game after a while", "%.0f s" % (time.time() - start), s["toast"])
            time.sleep(1)
            n = len(s["clips"])
            a.clip()
            s = a.state()
            check(s["chimes"] == [1, 1] and title(s) == words and s["toast"]["kind"] == "Failed", name + ": such a clip is kept, but not said saved", s["chimes"], s["toast"])
            check(len(s["clips"]) == n + 1 and s["words"].startswith(words), name + ": and the window says it too", s["words"])
            if name == "still":
                # (a folder that is on no disk: that the clip is elsewhere matters less than that nothing is in it)
                free = next(x for x in "QRSTUVWXYZ" if not os.path.exists(x + ":\\"))
                a.cmd("set", key="folder", value=free + ":\\Clips")
                time.sleep(1.1)
                a.clip()
                s = a.state()
                check(s["chimes"] == [1, 2] and title(s) == words, name + ": in the usual folder too", s["chimes"], s["toast"])
            a.cmd("seen", what="gone")
            a.game(name="Another", secs=2, pid=2)
            check(a.live()["state"] == "Ready", name + ": the next game starts afresh", a.live()["state"])
    # what comes and goes is said once for each game
    with App("lacks-once", {"toast": True}) as a:
        still = "The game gives no picture"
        a.game(secs=3)
        a.cmd("tell", what="still")
        s = a.state()
        check(title(s) == still and s["live"]["state"] == "Wrong(NoPicture)", "no picture: it is said", s["toast"], s["live"]["state"])
        a.cmd("tell", what="right")
        a.clip()
        s = a.state()
        check(title(s).startswith("Clip saved") and s["chimes"] == [1, 0] and s["live"]["state"] == "Ready", "it is over: a clip in which something moves is said saved", s["toast"], s["chimes"])
        a.cmd("tell", what="still")
        s = a.state()
        check(title(s).startswith("Clip saved") and s["live"]["state"] == "Wrong(NoPicture)", "it comes back: only the window says it", s["toast"], s["live"]["state"])
        a.cmd("seen", what="gone")
        a.game(name="Another", secs=2, pid=2)
        a.cmd("tell", what="still")
        check(title(a.state()) == still, "it is said over another game", a.state()["toast"])
        a.cmd("ask", args=["--pause"])
        a.cmd("ask", args=["--resume"])
        a.cmd("seen", what="unknown", name="A Third", exe="third.exe", pid=3)
        a.wait(lambda s: s["live"]["state"].startswith("Ask"), 5)
        a.cmd("press")
        s = a.wait(lambda s: s["live"]["state"] == "Ready", 20)
        check(title(s) == "A Third is a game", "the key says that a program is a game", s["toast"])
        a.cmd("tell", what="still")
        check(title(a.state()) == still, "and over that one too", a.state()["toast"])
    # the window is closed: the icon near the clock says soon that the game is kept, and its menu at once
    with App("lacks-nothing", args=["--background"]) as a:
        start = time.time()
        a.cmd("seen", what="game", name="Test: the Game", exe="test.exe")
        a.wait(lambda s: not next(l for l in a.cmd("menu") if l["label"].startswith("Save"))["off"], 10)
        first = time.time() - start
        a.cmd("seen", what="gone")
        a.wait(lambda s: s["live"]["state"] == "Over", 5)
        start = time.time()
        a.cmd("seen", what="game", name="Another", exe="test.exe", pid=2)
        a.wait(lambda s: s["live"]["state"] == "Ready", 10)
        check(first < 2.5 and time.time() - start < 2.5, "the window closed, a game is soon said to be kept", "%.1f s, %.1f s" % (first, time.time() - start))
    # a microphone that takes a moment to come (a headset, after a sleep), while the window is closed: nothing is said
    with App("lacks-late", {"mic": True}, args=["--background"], env={"PLUME_REPLAY_DUMB": "0-3"}) as a:
        a.cmd("seen", what="game", name="Test: the Game", exe="test.exe")
        a.wait(lambda s: s["live"]["deaf"] == "NoMic", 5)
        time.sleep(9)
        s = a.state()
        check(not s["seen"] and not s["live"]["deaf"] and not s["toast"], "it comes three seconds later: nothing is said", s["live"]["deaf"], s["toast"])
    # one that goes away in the middle of a game
    with App("lacks-lost", {"mic": True}, env={"PLUME_REPLAY_DUMB": "4-"}) as a:
        a.game(secs=1)
        check(not a.live()["deaf"], "the microphone answers", a.live()["deaf"])
        a.wait(lambda s: s["live"]["deaf"] == "NoMic", 10)
        s = a.wait(lambda s: s["toast"], 15)
        check(title(s) == "The microphone does not answer", "it goes away during the game: it is said", s["toast"])
    # one that goes away while the game is in the taskbar
    with App("lacks-gone", {"mic": True}, env={"PLUME_REPLAY_DUMB": "9-"}) as a:
        start = time.time()
        a.game(secs=1)
        check(not a.live()["deaf"], "the microphone answers", a.live()["deaf"])
        a.cmd("seen", what="hidden")
        a.wait(lambda s: s["live"]["paused"], 12)
        time.sleep(max(0, 12 - (time.time() - start)))
        a.cmd("seen", what="game", name="Test: the Game", exe="test.exe")
        a.wait(lambda s: s["live"]["state"] == "Ready" and not s["live"]["paused"], 12)
        time.sleep(1.5)
        check(a.live()["deaf"] == "NoMic", "gone while the game was put away: the window says it", a.live()["deaf"])
        s = a.wait(lambda s: s["toast"], 15)
        check(title(s) == "The microphone does not answer", "and so does a word over the game", s["toast"])
    # one that goes away as the game is put in the taskbar, and is there again when it comes back
    with App("lacks-back", {"mic": True}, args=["--background"], env={"PLUME_REPLAY_DUMB": "2-12"}) as a:
        start = time.time()
        a.cmd("seen", what="game", name="Test: the Game", exe="test.exe")
        time.sleep(1)
        a.cmd("seen", what="hidden")
        a.wait(lambda s: s["live"]["deaf"] == "NoMic", 12)
        a.wait(lambda s: s["live"]["paused"], 12)
        time.sleep(max(0, 14 - (time.time() - start)))
        a.cmd("seen", what="game", name="Test: the Game", exe="test.exe")
        s = a.wait(lambda s: not s["live"]["deaf"], 12)
        check(not s["toast"], "there again when the game comes back: nothing is said", s["toast"])
    # the sound of the PC goes away for a moment, while the microphone is missing
    with App("lacks-two", {"mic": True}, env={"PLUME_REPLAY_DUMB": "0-", "PLUME_REPLAY_DUMB_PC": "3-7"}) as a:
        a.game(secs=1)
        check(a.live()["deaf"] == "NoMic", "the microphone is missing", a.live()["deaf"])
        a.wait(lambda s: s["live"]["deaf"] == "NoSound", 12)
        s = a.wait(lambda s: s["live"]["deaf"] != "NoSound", 12)
        check(s["live"]["deaf"] == "NoMic", "the sound of the PC goes away and comes back: the microphone is still said missing", s["live"]["deaf"])
    # a microphone that does not answer: said once for each game
    with App("lacks-mic", {"mic": True, "toast": True}, env={"PLUME_REPLAY_DUMB": "0-"}) as a:
        a.game(secs=1)
        check(a.live()["deaf"] == "NoMic" and not a.state()["toast"], "a missing microphone is not said at once", a.state()["toast"])
        s = a.wait(lambda s: s["toast"], 15)
        first = s["toast"]
        check(first["title"] == "The microphone does not answer" and first["kind"] == "Failed", "then it is said over the game", first)
        a.clip()
        check(a.state()["chimes"] == [1, 0] and title(a.state()).startswith("Clip saved"), "clips are saved all the same", a.state()["toast"])
        time.sleep(6)
        check(title(a.state()).startswith("Clip saved"), "it is not said twice", a.state()["toast"])
        # (a word over the game goes away by itself, whatever the window shows meanwhile)
        c = a.state()["clips"][0]
        a.cmd("go", id=c["id"])
        a.wait(lambda s: s["this"]["playing"], 15)
        time.sleep(1.1)
        a.clip()
        s = a.wait(lambda s: s["toast"]["at"], 5)
        a.cmd("go", id=c["id"])
        a.wait(lambda s: s["this"]["playing"], 15)
        time.sleep(4)
        s = a.state()
        check(s["this"]["playing"] and not s["toast"]["at"], "a clip plays in the window, and the word over the game is gone", s["this"]["playing"], s["toast"])
    # an encoder that takes pictures and gives none back: another try, and nothing is said ready before
    with App("lacks-encoder", env={"PLUME_REPLAY_MUTE": "1"}) as a:
        start = time.time()
        a.cmd("seen", what="game", name="Test: the Game", exe="test.exe")
        time.sleep(2)
        l = a.live()
        check(l["state"] == "Starting" and not l["encoder"], "a silent encoder: not said ready", l["state"], l["encoder"])
        a.wait(lambda s: s["live"]["state"] == "Ready", 20)
        print("       another one after %.1f s" % (time.time() - start))
        time.sleep(4)
        check(decodes(a.clip()["path"]) and a.state()["chimes"] == [1, 0], "then clips are saved")
    # no encoder that works: the trial does not say that it is Windows that gives no picture, nor only that a sound is missing
    with App("lacks-trial", {"mic": True}, asked=False, env={"PLUME_REPLAY_MUTE": "99", "PLUME_REPLAY_DUMB": "0-"}) as a:
        a.click("Try")
        s = a.wait(lambda s: not s["live"]["trying"], 25)
        check("refuses to encode" in (s["words"] or ""), "the trial says what is wrong", s["words"])
    # a microphone that is missing, or that only comes a moment later
    for dumb, words in [("0-", "The microphone does not answer"), ("0-2", "All works")]:
        with App("lacks-trial-mic", {"mic": True}, asked=False, env={"PLUME_REPLAY_DUMB": dumb}) as a:
            a.click("Try")
            s = a.wait(lambda s: not s["live"]["trying"], 25)
            check((s["words"] or "").startswith(words), "the trial, with a microphone that does not answer during %s s" % dumb, s["words"])
    # the graphics card gives up during an export: it is begun again, twice at most
    for times in (1, 3):
        # (pictures that weigh what those of a game do: the first try has already written a part of the new file)
        with App("lacks-export-%d" % times, env={"PLUME_REPLAY_GIVES_UP": str(times), "PLUME_REPLAY_BUSY": "1"}) as a:
            a.game(secs=9)
            c = a.clip()
            a.cmd("seen", what="gone")
            a.cmd("go", id=c["id"])
            a.wait(lambda s: s["this"]["ready"] and s["this"]["learnt"], 15)
            a.click("Btn(Phones)")
            n = {k["id"] for k in a.state()["clips"]}
            a.click("Btn(PhonesSave)")
            s = a.wait(lambda s: s["making"] is None, 60)
            new = [k for k in a.state()["clips"] if k["id"] not in n]
            if times == 1:
                v, w0 = facts(new[0]["path"])["tracks"]["vide"], facts(c["path"])["tracks"]["vide"]
                check(decodes(new[0]["path"]) and abs(v["secs"] - w0["secs"]) < 0.06, "the card gives up once: the new clip is whole", v, w0)
            else:
                check(not new and "refused to encode" in s["words"], "three times: it is said", s["words"])
                files = [f for _, _, fs in os.walk(os.path.join(a.dir, "Videos")) for f in fs]
                check(len(files) == 1, "and nothing is left behind", files)
    # a disk that refuses: the clip stays in memory, and the key is kept for it, even once all is turned off
    a = App("lacks-disk")
    with a:
        put = os.path.join(a.dir, "Videos")
        shutil.rmtree(put, ignore_errors=True)
        open(put, "w").close()
        a.game(secs=4)
        a.cmd("press")
        s = a.wait(lambda s: s["chimes"][1], 15)
        check(title(s) == "The clip could not be saved" and s["words"].startswith(title(s)) and not s["clips"], "the disk refuses: it is said, over the game too", s["toast"], s["words"])
        a.cmd("ask", args=["--pause"])
        s = a.wait(lambda s: s["live"]["state"] == "Off", 12)
        save = next(l for l in a.cmd("menu") if l["label"].startswith("Save"))
        check(s["live"]["takes"] and not save["off"], "turned off, the key and the icon can still save it", s["live"]["takes"], save)
        os.remove(put)
        time.sleep(1.1)
        a.clip()
        s = a.state()
        check(s["chimes"] == [1, 1] and decodes(s["clips"][0]["path"]) and not s["live"]["takes"], "there is room again: it is saved", s["chimes"], s["live"]["takes"])
        # refused again, then a program that may be a game fills the screen: the key was promised to the clip
        shutil.rmtree(put, ignore_errors=True)
        open(put, "w").close()
        a.cmd("ask", args=["--resume"])
        a.game(secs=3)
        a.cmd("press")
        a.wait(lambda s: s["chimes"][1] == 2, 15)
        a.cmd("ask", args=["--pause"])
        a.cmd("ask", args=["--resume"])
        a.cmd("seen", what="unknown", name="A Player", exe="player.exe", pid=2)
        s = a.wait(lambda s: s["live"]["state"].startswith("Ask"), 5)
        check(title(s) == "The clip could not be saved", "nothing is asked over the screen while a clip waits for the key", s["toast"])
        os.remove(put)
        time.sleep(1.1)
        a.clip()
        s = a.state()
        check(decodes(s["clips"][0]["path"]) and not s["set"]["games"], "the key saves the clip, and says nothing of the program", s["set"]["games"])
        check(title(s) == "Is A Player a game?", "then it is asked", s["toast"])
    # a disk that takes its time: the key does not mean something else meanwhile
    with App("lacks-slow", env={"PLUME_REPLAY_SLOW": "5"}) as a:
        a.game(secs=3)
        a.cmd("press")
        time.sleep(1.1)
        a.cmd("ask", args=["--pause"])
        a.cmd("ask", args=["--resume"])
        a.cmd("seen", what="unknown", name="A Player", exe="player.exe", pid=2)
        s = a.wait(lambda s: s["live"]["state"].startswith("Ask"), 5)
        check(s["live"]["saving"] and not s["toast"], "nothing is asked while a clip is being written", s["live"]["saving"], s["toast"])
        a.cmd("press")
        time.sleep(0.5)
        s = a.state()
        check(s["live"]["saving"] and not s["set"]["games"] and s["chimes"] == [0, 0], "and the key says nothing", s["live"]["saving"], s["set"]["games"], s["chimes"])
        s = a.wait(lambda s: not s["live"]["saving"], 12)
        check(s["chimes"] == [1, 0] and title(s) == "Is A Player a game?", "once it is saved, it is asked", s["chimes"], s["toast"])
        time.sleep(1.1)
        a.cmd("press")
        s = a.wait(lambda s: s["live"]["state"] == "Ready", 20)
        check(title(s) == "A Player is a game", "and the key says yes", s["toast"])
    # it is quit while a clip is being written, and the chosen folder cannot be reached: the next start lists it
    free = next(x for x in "QRSTUVWXYZ" if not os.path.exists(x + ":\\"))
    a = App("lacks-away", {"folder": free + ":\\Clips"}, env={"PLUME_REPLAY_SLOW": "3"})
    a.game(secs=3)
    a.cmd("press")
    a.cmd("ask", args=["--quit"])
    a.p.wait(20)
    with App("lacks-away", keep=True) as a:
        s = a.wait(lambda s: s["library"]["ready"] or s["library"]["lost"], 15)
        time.sleep(1)
        s = a.state()
        check(len(s["clips"]) == 1 and decodes(s["clips"][0]["path"]), "it is quit while a clip is written elsewhere: the next start lists it", s["library"], s["clips"])


def main():
    global EXE, SHOTS
    args = sys.argv[1:]
    SHOTS = os.path.abspath(args.pop(args.index("--shots") + 1)) if "--shots" in args else None
    args = [x for x in args if x != "--shots"]
    if not args:
        raise SystemExit(__doc__)
    EXE, parts = os.path.abspath(args[0]), args[1:] or PARTS
    if desktop_name().lower() == "default":
        sys.exit(again_out_of_sight(60 * len(parts) + 60 + 300 * ("lacks" in parts)))
    if SHOTS:
        os.makedirs(SHOTS, exist_ok=True)
    for p in parts:
        start = time.time()
        print("%s: %s" % (p, globals()["part_" + p].__doc__))
        try:
            globals()["part_" + p]()
        except (AssertionError, OSError, StopIteration, KeyError, TypeError, IndexError) as e:
            check(False, "%s stopped: %r" % (p, e))
        print("  (%.0f s)" % (time.time() - start))
    print("%d good, %d wrong" % (ok, fail))
    sys.exit(1 if fail else 0)


if __name__ == "__main__":
    main()
