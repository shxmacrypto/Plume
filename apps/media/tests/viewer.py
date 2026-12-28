# -*- coding: utf-8 -*-
"""Plume Media, what the viewer owes to a changing world: the window's size (full screen, maximized), a file changed or
turned meanwhile, a library scan that ends while something else was done, a slideshow, a still photo, long paths, films.

    cargo build --profile fast -p plume-media --features test-hook
    python apps/media/tests/viewer.py <plume-media.exe> [--port 47772] [--only size,changed,scan,turn,slides,still,long,film]

Needs Pillow; the films need an ffmpeg with lavfi. Everything in a temporary folder; no sound, no focus, no real library,
registry, clipboard nor Recycle Bin. To be started on another desktop: it changes the size of the window often."""
import ctypes, json, os, random, shutil, socket, subprocess, sys, tempfile, time
from ctypes import wintypes as wt
from PIL import Image

sys.stdout.reconfigure(encoding="utf-8")
EXE = os.path.abspath(sys.argv[1])
arg = lambda name, other: sys.argv[sys.argv.index(name) + 1] if name in sys.argv else other
PORT = int(arg("--port", "47772"))
ONLY = [s for s in arg("--only", "").split(",") if s]
ROOT = tempfile.mkdtemp(prefix="plume-media-viewer-")
u32 = ctypes.windll.user32
u32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
u32.MonitorFromWindow.restype = ctypes.c_void_p
passed, failed = 0, []


class MI(ctypes.Structure):
    _fields_ = [("cb", wt.DWORD), ("all", wt.RECT), ("work", wt.RECT), ("flags", wt.DWORD)]


def check(label, ok, found=""):
    global passed
    if ok:
        passed += 1
        print("PASS " + label, flush=True)
    else:
        failed.append(label)
        print("FAIL %s   %s" % (label, found), flush=True)


def picture(path, w, h, rgb, when=None, **more):
    Image.new("RGB", (w, h), rgb).save(path, **more)
    if when:
        os.utime(path, (when, when))


class App:
    """One start of the program, with its own data folder unless `data` is given."""

    def __init__(self, library="", data=None):
        self.data = data or tempfile.mkdtemp(prefix="data-", dir=ROOT)
        env = {k: v for k, v in os.environ.items() if not k.startswith("PLUME_")}
        env.update(LOCALAPPDATA=os.path.join(ROOT, "local"), APPDATA=os.path.join(ROOT, "roaming"), PLUME_MEDIA_DIR=self.data, PLUME_MEDIA_LIBRARY=library,
                   PLUME_MEDIA_REG_ROOT=r"Software\PlumeSuiteTest\MediaClasses", PLUME_MEDIA_NOACTIVATE="1", PLUME_MEDIA_MUTE="1",
                   PLUME_MEDIA_TEST_PORT=str(PORT), PLUME_SUITE_LANG="en", PLUME_SUITE_THEME="dark")
        self.p = subprocess.Popen([EXE], env=env)
        for _ in range(300):
            try:
                self.s = socket.create_connection(("127.0.0.1", PORT), timeout=60)
                break
            except OSError:
                time.sleep(0.1)
        self.f = self.s.makefile("rw", encoding="utf-8", newline="\n")
        self.h = ctypes.c_void_p(self.k("state")["hwnd"])

    def k(self, cmd, **more):
        self.f.write(json.dumps({"cmd": cmd, **more}) + "\n")
        self.f.flush()
        return json.loads(self.f.readline())

    def key(self, vk, **more):
        return self.k("key", vk=vk, **more)

    def wait(self, test, secs=15):
        end = time.time() + secs
        while True:
            st = self.k("state")
            try:
                if test(st):
                    return st
            except TypeError:  # (nothing open yet)
                pass
            if time.time() > end:
                return st
            time.sleep(0.03)

    def rects(self):
        return {h["id"]: h["rect"] for h in self.k("hits")}

    def open(self, path):
        r = self.k("open", path=path)
        assert r.get("ok"), (path, r)
        return self.wait(lambda s: s["open"]["path"] == path and (s["open"]["video"] or s["open"]["photo"]["decoded"] or s["open"]["photo"]["error"]))

    def client(self):
        """The inside of the window: left, top, width, height on the screen, in pixels."""
        r, p = wt.RECT(), wt.POINT(0, 0)
        u32.GetClientRect(self.h, ctypes.byref(r))
        u32.ClientToScreen(self.h, ctypes.byref(p))
        return p.x, p.y, r.right, r.bottom

    def window(self):
        r = wt.RECT()
        u32.GetWindowRect(self.h, ctypes.byref(r))
        return r.left, r.top, r.right, r.bottom

    def monitor(self):
        m = MI(cb=ctypes.sizeof(MI))
        u32.GetMonitorInfoW(ctypes.c_void_p(u32.MonitorFromWindow(self.h, 2)), ctypes.byref(m))
        return m.all.left, m.all.top, m.all.right - m.all.left, m.all.bottom - m.all.top

    def size(self, w, h):
        u32.SetWindowPos(self.h, None, 0, 0, w, h, 0x0002 | 0x0004 | 0x0010)

    def stage(self, full):
        """Its width and height in pixels, and what is left free around a photo."""
        s = u32.GetDpiForWindow(self.h) / 96
        _, _, w, h = self.client()
        return (w, h, 0) if full else (w, h - (44 + 76) * s, 16 * s)

    def fit(self, st):
        d = st["open"]["photo"]["decoded"]
        w, h, m = self.stage(st["fullscreen"])
        return min((w - m) / d["full_w"], (h - m) / d["full_h"], 1.0)

    def fitted(self, label):
        time.sleep(0.4)
        st = self.wait(lambda s: abs(s["open"]["photo"]["zoom"] - self.fit(s)) < 0.002, 3)
        ph = st["open"]["photo"]
        check(label, ph["fit"] and abs(ph["zoom"] - self.fit(st)) < 0.002, (ph["zoom"], self.fit(st), self.client()))

    def alive(self):
        return self.p.poll() is None

    def close(self):
        if self.alive():
            u32.PostMessageW(self.h, 0x0010, 0, 0)
            try:
                self.p.wait(10)
            except subprocess.TimeoutExpired:
                self.p.kill()


running = []


def start(*a, **k):
    running.append(App(*a, **k))
    return running[-1]


def folder(name):
    d = os.path.join(ROOT, name)
    os.makedirs(d)
    return d


def zoomed(a):
    return bool(u32.IsZoomed(a.h))


F, ESC, LEFT, RIGHT, HOME, R, F5, ENTER, DEL, S = 0x46, 0x1B, 0x25, 0x27, 0x24, 0x52, 0x74, 0x0D, 0x2E, 0x53


def test_size():
    """The photo follows the window; full screen covers the screen, and gives back the window as it was."""
    d = folder("size")
    picture(os.path.join(d, "a.png"), 5000, 3000, (90, 140, 60))
    picture(os.path.join(d, "b.png"), 300, 200, (60, 90, 160))
    a = start()
    a.open(os.path.join(d, "a.png"))
    a.fitted("a photo larger than the window opens whole")
    normal = a.window()
    a.key(F)
    a.fitted("it takes the whole of the full screen")
    check("full screen covers the screen, from an ordinary window", a.client() == a.monitor(), (a.client(), a.monitor()))
    a.key(F)
    a.fitted("and is whole again in the window")
    check("the window comes back where it was", a.window() == normal and not zoomed(a), (a.window(), normal))
    a.k("click", id="Max")
    a.fitted("maximized, the photo grows")
    check("(the window is maximized)", zoomed(a))
    big = a.window()
    a.key(F)
    a.fitted("full screen from a maximized window: the photo takes it whole")
    check("full screen covers the screen, from a maximized window", a.client() == a.monitor(), (a.client(), a.monitor()))
    a.key(ESC)
    a.fitted("back to the maximized window")
    check("the window is maximized again, at its place", zoomed(a) and a.window() == big, (zoomed(a), a.window(), big))
    a.k("click", id="Max")
    a.fitted("given back its size, the photo shrinks")
    check("the ordinary place was not forgotten", a.window() == normal, (a.window(), normal))
    a.size(900, 620)
    a.fitted("a window made smaller")
    a.size(1240, 800)
    a.fitted("and larger")
    a.key(0x54)
    time.sleep(0.4)
    a.key(0x54)
    a.fitted("the strip hidden and shown again")
    # a zoom chosen by hand stays, its edges on the stage
    a.key(0x31)
    st = a.k("state")
    r = a.rects()["Stage"]
    a.k("drag", x=r[0] + 200, y=r[1] + 200, x2=r[0] + 5000, y2=r[1] + 5000)
    far = a.k("state")["open"]["photo"]
    a.key(F)
    time.sleep(0.5)
    st = a.k("state")
    ph, s = st["open"]["photo"], u32.GetDpiForWindow(a.h) / 96
    w, h, _ = a.stage(True)
    room = ((5000 - w) / 2 / s, (3000 - h) / 2 / s)
    check("a zoom chosen by hand stays in full screen", ph["zoom"] == 1.0 and not ph["fit"], ph)
    check("and no edge leaves the screen", ph["ox"] <= max(0, room[0]) + 1 and ph["oy"] <= max(0, room[1]) + 1, (far["ox"], far["oy"], ph["ox"], ph["oy"], room))
    a.key(ESC)
    a.key(0x30)
    a.fitted("0 shows it whole")
    a.close()


def test_changed():
    """A photo saved again by another program shows as it is now."""
    d = folder("changed")
    one, two = os.path.join(d, "a.png"), os.path.join(d, "b.png")
    picture(one, 400, 300, (200, 60, 60))
    picture(two, 320, 200, (60, 60, 200))
    a = start()
    size = lambda s: (s["open"]["photo"]["decoded"]["full_w"], s["open"]["photo"]["decoded"]["full_h"])
    a.open(one)
    a.wait(lambda s: len(s["decoded_cache"]) == 2)
    a.key(RIGHT)
    a.key(LEFT)
    st = a.wait(lambda s: s["open"]["path"] == one and s["open"]["photo"]["decoded"])
    time.sleep(0.5)
    st = a.k("state")
    check("a file that did not change is not read again", size(st) == (400, 300) and sum("a.png" in l for l in st["log"]) == 1, st["log"])
    picture(one, 300, 500, (60, 200, 60))
    a.key(RIGHT)
    a.key(LEFT)
    st = a.wait(lambda s: s["open"]["path"] == one and size(s) == (300, 500), 5)
    check("saved again meanwhile: next, previous, the new picture", size(st) == (300, 500), size(st))
    check("whole on the stage", abs(st["open"]["photo"]["zoom"] - a.fit(st)) < 0.002, st["open"]["photo"])
    picture(two, 640, 480, (90, 60, 200))
    a.key(RIGHT)
    st = a.wait(lambda s: s["open"]["path"] == two and size(s) == (640, 480), 5)
    check("and its neighbour, decoded ahead", size(st) == (640, 480), size(st))
    a.k("back")
    picture(two, 200, 200, (90, 60, 20))
    a.open(two)
    st = a.wait(lambda s: s["open"]["path"] == two and size(s) == (200, 200), 5)
    check("closed and opened again: the new picture", size(st) == (200, 200), size(st))
    a.close()


def ffmpeg():
    for d in os.environ["PATH"].split(os.pathsep):
        f = os.path.join(d, "ffmpeg.exe")
        if os.path.isfile(f) and b"lavfi" in subprocess.run([f, "-hide_banner", "-devices"], capture_output=True).stdout:
            return f


def film(path, size="320x180", secs=20.0, rate=25):
    subprocess.run([ffmpeg(), "-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=s=%s:r=%d:d=%s" % (size, rate, secs), "-c:v", "libx264", "-pix_fmt", "yuv420p", path], check=True)


def test_scan():
    """A scan of the library that ends does not undo what was done while it ran."""
    d = folder("scan")
    base, n = 1_790_000_000, 2500
    exif = Image.Exif()
    exif[0x0112] = 1
    seed = os.path.join(ROOT, "seed.jpg")
    noise = Image.effect_noise((900, 600), 60).convert("RGB")
    noise.save(seed, quality=95)
    for i in range(n):
        shutil.copyfile(seed, os.path.join(d, "p%04d.jpg" % i))
        os.utime(os.path.join(d, "p%04d.jpg" % i), (base - i * 60, base - i * 60))
    # (first in the folder and first in the timeline: the scan has read them long before it ends)
    for i, name in enumerate(["a0.jpg", "a1.jpg", "a2.jpg"]):
        picture(os.path.join(d, name), 600, 400, (40 + 60 * i, 90, 130), base + 9000 - i * 60, exif=exif)
    has_film = ffmpeg() is not None
    if has_film:
        film(os.path.join(d, "a3.mp4"), "180x320", 3)
        os.utime(os.path.join(d, "a3.mp4"), (base + 8000, base + 8000))
    total = n + 3 + has_film
    a = start(d)
    st = a.wait(lambda s: s["items"] == total and not s["scanning"], 120)
    check("(the library is read)", st["items"] == total, st["items"])
    a.close()
    # every other file has another date: the next start reads them all again, while the kept list shows
    for i in range(n):
        os.utime(os.path.join(d, "p%04d.jpg" % i), (base - i * 60 - 7, base - i * 60 - 7))
    if has_film:
        shutil.rmtree(os.path.join(a.data, "thumbs2"), ignore_errors=True)
        rows = open(os.path.join(a.data, "library.tsv"), encoding="utf-8").read()
        with open(os.path.join(a.data, "library.tsv"), "w", encoding="utf-8", newline="\n") as o:
            o.write("\n".join("\t".join(l.split("\t")[:5] + ["0.000"]) if "a3.mp4" in l else l for l in rows.splitlines()) + "\n")
    a = start(d, data=a.data)
    st = a.wait(lambda s: s["bitmaps"] > 3)
    time.sleep(0.6)
    a.k("click", id="Tile(0)", ctrl=True)
    a.key(DEL)
    a.key(ENTER)
    st = a.wait(lambda s: s["items"] == total - 1, 5)
    a.k("click", id="Tile(0)")
    a.wait(lambda s: s["open"]["photo"]["decoded"])
    a.key(R)
    a.wait(lambda s: any(l.startswith("rotated") for l in s["log"]), 5)
    a.key(ESC)
    st = a.k("state")
    check("(the scan still runs)", st["scanning"] and st["open"] is None, st["log"][-3:])
    st = a.wait(lambda s: not s["scanning"], 120)
    check("a file deleted during the scan does not come back", st["items"] == total - 1, (st["items"], total - 1))
    r = a.rects()
    shape = lambda k: r["Tile(%d)" % k][2] / r["Tile(%d)" % k][3]
    check("a photo turned during the scan keeps its new shape", abs(shape(0) - 400 / 600) < 0.08, shape(0))
    if has_film:
        check("an upright film keeps the shape its thumbnail gave", abs(shape(2) - 180 / 320) < 0.08, shape(2))
    a.close()
    lines = [l.split("\t") for l in open(os.path.join(a.data, "library.tsv"), encoding="utf-8").read().splitlines()]
    of = lambda name: [l for l in lines if l[0].endswith("\\" + name)]
    check("the list kept says the same", len(lines) == total - 1 and not of("a0.jpg") and abs(float(of("a1.jpg")[0][5]) - 400 / 600) < 0.01, (len(lines), of("a1.jpg")))
    # a menu open on a picture when the scan brings others before it
    for i in range(n):
        os.utime(os.path.join(d, "p%04d.jpg" % i), (base - i * 60 - 13, base - i * 60 - 13))
    a = start(d, data=a.data)
    a.wait(lambda s: s["items"] == total - 1 and s["list"] == total - 1)
    a.wait(lambda s: "Tile(1)" in a.rects())
    picture(os.path.join(d, "zz.jpg"), 600, 400, (250, 250, 90), base + 20000)
    a.k("rclick", id="Tile(1)")
    st = a.k("state")
    menu = st["menu"]
    check("(a menu is open while the scan runs)", st["scanning"] and menu, menu)
    st = a.wait(lambda s: not s["scanning"], 120)
    check("(a newer picture came before it)", st["items"] == total, st["items"])
    if st["menu"]:
        a.k("click", id="Menu(%d)" % menu.index("Add to favorites"))
    favs = json.load(open(os.path.join(a.data, "store.json"), encoding="utf-8"))["favorites"] if os.path.exists(os.path.join(a.data, "store.json")) else []
    check("the menu works on the picture it was opened on", [os.path.basename(f) for f in favs] in ([], ["a2.jpg"]), favs)
    check("(and is not lost)", bool(favs), favs)
    a.close()


def test_turn():
    """Left and seen again while its file is being turned, a photo shows as it is."""
    d = folder("turn")
    random.seed(4)
    big = os.path.join(d, "a.png")
    Image.effect_noise((4200, 3000), 90).convert("RGB").save(big, compress_level=1)
    picture(os.path.join(d, "b.png"), 300, 200, (60, 90, 160))
    a = start()
    size = lambda s: (s["open"]["photo"]["decoded"]["full_w"], s["open"]["photo"]["decoded"]["full_h"])
    done = lambda s, k: sum(l.startswith("rotated") for l in s["log"]) == k
    settled = lambda s: s["open"]["photo"]["decoded"] and s["open"]["photo"]["written"] == 0
    a.open(big)
    a.wait(lambda s: len(s["decoded_cache"]) == 2)
    a.key(R)
    a.key(RIGHT)
    a.key(LEFT)
    st = a.k("state")
    check("(the file is not written yet)", done(st, 0), st["log"][-2:])
    check("seen again meanwhile, it shows turned", st["open"]["photo"]["turns"] == 1, st["open"]["photo"])
    a.wait(lambda s: done(s, 1), 60)
    st = a.wait(lambda s: settled(s) and size(s) == (3000, 4200), 30)
    check("written, it shows turned once", size(st) == (3000, 4200) and st["open"]["photo"]["turns"] == 0, st["open"]["photo"])
    # twice, quickly; left and seen again when the first is written and the second is not
    a.key(R)
    a.key(R)
    a.wait(lambda s: done(s, 2), 60)
    a.key(RIGHT)
    a.key(LEFT)
    a.wait(lambda s: done(s, 3), 60)
    st = a.wait(lambda s: settled(s) and size(s) == (3000, 4200) and s["open"]["photo"]["turns"] == 0, 30)
    check("two more turns: the file and the screen agree", size(st) == (3000, 4200) and st["open"]["photo"]["turns"] == 0, st["open"]["photo"])
    # seen again just after the writing, while it is decoded
    a.key(R)
    a.wait(lambda s: done(s, 4), 60)
    a.key(RIGHT)
    a.key(LEFT)
    st = a.wait(lambda s: settled(s) and size(s) == (4200, 3000), 30)
    time.sleep(1)
    st = a.k("state")
    check("seen again while it is decoded, it shows as its file", size(st) == (4200, 3000) and st["open"]["photo"]["turns"] == 0, st["open"]["photo"])
    # a file that cannot be written: the turn is taken back, whichever way it is seen
    hold = open(big, "rb")
    a.key(R)
    a.key(RIGHT)
    a.key(LEFT)
    st = a.wait(lambda s: any("rotate failed" in l for l in s["log"]), 60)
    st = a.k("state")
    check("not written: it shows as its file", size(st) == (4200, 3000) and st["open"]["photo"]["turns"] == 0 and any("rotate failed" in l for l in st["log"]), (st["open"]["photo"], st["log"][-1]))
    hold.close()
    a.close()
    # a format that Plume Media does not write: the turn is its own, once
    d = folder("turn-view")
    Image.effect_noise((3000, 2000), 90).convert("RGB").save(os.path.join(d, "a.webp"), quality=90)
    picture(os.path.join(d, "b.png"), 300, 200, (60, 90, 160))
    a = start()
    st = a.open(os.path.join(d, "a.webp"))
    if st["open"]["photo"]["decoded"]:
        a.wait(lambda s: len(s["decoded_cache"]) == 2)
        a.key(R)
        a.key(RIGHT)
        a.key(LEFT)
        time.sleep(1)
        st = a.k("state")
        check("turned in Plume Media only, once", st["open"]["photo"]["turns"] == 1, st["open"]["photo"])
    else:
        print("SKIP the format not written: no codec for it")
    a.close()
    # the question of a file that would lose something: given up, or answered "in Plume Media only"
    d = folder("turn-ask")
    asked = os.path.join(d, "a.tif")
    Image.new("F", (400, 300), 0.5).save(asked)
    picture(os.path.join(d, "b.png"), 300, 200, (60, 90, 160))
    a = start()
    a.open(asked)
    for vk, turns, label in [(ESC, 0, "the question given up, it is as before"), (ENTER, 1, "in Plume Media only: turned once")]:
        # (R does nothing on a photo that is not read yet)
        a.wait(lambda s: s["open"]["path"] == asked and s["open"]["photo"]["decoded"])
        a.key(R)
        st = a.wait(lambda s: s["ask"])
        check("(the question comes)", st["ask"] and st["open"]["photo"]["turns"] == 1, st["ask"])
        a.key(vk)
        now = a.k("state")["open"]["photo"]["turns"]
        a.key(RIGHT)
        a.key(LEFT)
        again = a.k("state")["open"]["photo"]["turns"]
        check(label, (now, again) == (turns, turns), (now, again))
    a.close()


def test_slides():
    """The slideshow gives a whole delay to what the person chose, and lets a film end."""
    d = folder("slides")
    for i in range(4):
        picture(os.path.join(d, "p%d.png" % i), 300, 200, (60 * i, 90, 130))
    films = ffmpeg() is not None
    if films:
        film(os.path.join(d, "q.mp4"), secs=6)
        with open(os.path.join(d, "r.mp4"), "wb") as o:
            o.write(b"not a film" * 50)
    moving = [Image.new("RGB", (300, 200), (60 * i, 200, 90)) for i in range(4)]
    moving[0].save(os.path.join(d, "s.gif"), save_all=True, append_images=moving[1:], duration=50, loop=0)
    a = start()
    a.k("set", key="slideshow", value=3)
    a.open(os.path.join(d, "p0.png"))
    a.key(S)
    time.sleep(2.4)
    a.key(RIGHT)
    t = time.time()
    st = a.k("state")
    check("(the arrow moves the slideshow)", st["open"]["pos"] == 1 and st["slideshow"], st["open"]["pos"])
    time.sleep(1.6)
    check("a photo chosen by hand is not taken away at once", a.k("state")["open"]["pos"] == 1, a.k("state")["open"]["pos"])
    a.wait(lambda s: s["open"]["pos"] == 2, 6)
    check("it stays a whole delay", 2.8 < time.time() - t < 4.5, time.time() - t)
    if films:
        a.key(RIGHT)
        a.key(0x22)
        st = a.wait(lambda s: s["open"]["path"].endswith("q.mp4") and s["open"]["video"]["playing"], 10)
        t = time.time()
        check("(a film is reached by hand)", st["open"]["path"].endswith("q.mp4") and st["slideshow"], st["open"]["path"])
        st = a.wait(lambda s: not s["open"]["path"].endswith("q.mp4"), 20)
        check("a film is seen to its end, then the slideshow goes on", 5 < time.time() - t < 9 and st["open"]["path"].endswith("s.gif"), (time.time() - t, st["open"]["path"]))
        t = time.time()
        st = a.wait(lambda s: s["open"]["path"].endswith("p0.png"), 9)
        check("an animated picture stays a whole delay, no longer", 2.5 < time.time() - t < 4.5, (time.time() - t, st["open"]["path"]))
        a.key(0x21)
        a.key(0x21)
        st = a.wait(lambda s: s["open"]["video"] and s["open"]["video"]["error"], 10)
        check("(a film that cannot play)", st["open"]["path"].endswith("r.mp4"), st["open"]["path"])
        st = a.wait(lambda s: s["open"]["photo"], 8)
        check("the slideshow leaves a film that cannot play", st["open"]["photo"] is not None and st["slideshow"], st["open"]["path"])
    a.k("open", path=os.path.join(d, "p3.png"))
    time.sleep(3.6)
    st = a.k("state")
    check("a file opened from elsewhere stays: the slideshow is over", st["open"]["path"].endswith("p3.png") and not st["slideshow"], (st["open"]["path"], st["slideshow"]))
    a.close()


def test_still():
    """A photo nobody touches is not drawn again and again."""
    d = folder("still")
    for i in range(3):
        picture(os.path.join(d, "p%d.png" % i), 1600, 1200, (60 * i, 90, 130))
    a = start()
    a.open(os.path.join(d, "p0.png"))
    a.k("move", x=500, y=400)
    time.sleep(2)

    def drawn(secs):
        n = a.k("state")["frames"]
        time.sleep(secs)
        return a.k("state")["frames"] - n

    n = drawn(3)
    check("a photo at rest is not drawn again", n <= 2, n)
    a.key(F)
    a.k("move", x=520, y=410)
    time.sleep(0.6)
    # (Trash is a button of the bar: gone with it)
    check("in full screen the bar shows while the mouse moves", "Trash" in a.rects())
    time.sleep(3.4)
    check("and goes by itself", "Trash" not in a.rects(), list(a.rects())[:4])
    n = drawn(3)
    check("then nothing is drawn any more", n <= 2, n)
    a.k("move", x=560, y=420)
    time.sleep(0.6)
    check("it comes back with the mouse", "Trash" in a.rects())
    a.key(ESC)
    r = a.rects()
    check("every thumbnail of the strip has its picture", a.wait(lambda s: s["bitmaps"] >= 3, 5)["bitmaps"] >= 3, r)
    if ffmpeg():
        film(os.path.join(d, "q.mp4"))
        a.open(os.path.join(d, "q.mp4"))
        a.wait(lambda s: s["open"]["video"]["playing"] and s["open"]["video"]["frames"] > 5)
        n = drawn(1)
        check("a film that plays is drawn all the time", n > 15, n)
        a.key(0x44, ctrl=True)
        said = a.k("state")["toast"]
        st = a.wait(lambda s: s["toast"] is None, 8)
        check("a message goes by itself over a film that plays", said and st["toast"] is None and st["open"]["video"]["playing"], (said, st["toast"]))
        a.key(0x20)
        time.sleep(1)
        n = drawn(3)
        check("in pause it is at rest", n <= 2, n)
        before = a.k("state")["open"]["video"]["frames"]
        a.key(RIGHT)
        st = a.wait(lambda s: s["open"]["video"]["frames"] > before, 5)
        check("moved while in pause, its new picture shows", st["open"]["video"]["frames"] > before, (before, st["open"]["video"]))
        # (Windows sometimes ends its search without the picture, on a slow processor above all: to be claimed)
        missed = 0
        for i in range(20):
            before = a.k("state")["open"]["video"]["frames"]
            a.key(LEFT if i % 2 == 0 else RIGHT)
            missed += a.wait(lambda s: s["open"]["video"]["frames"] > before, 2)["open"]["video"]["frames"] <= before
            time.sleep(0.1)
        check("and so each time", missed == 0, missed)
        a.k("seek", t=19)
        a.key(0x20)
        a.wait(lambda s: s["open"]["video"]["ended"], 10)
        time.sleep(1)
        n = drawn(3)
        check("at its end too", n <= 2, n)
        a.k("seek", t=5)
        a.k("state")
        st = a.wait(lambda s: s["open"]["video"]["playing"] and not s["open"]["video"]["ended"], 5)
        n = drawn(1)
        check("taken back from there, it plays and is drawn", n > 15 and st["open"]["video"]["pos"] < 10, (n, st["open"]["video"]))
    a.close()
    # opened while its page still glides
    d = folder("glide")
    for i in range(80):
        picture(os.path.join(d, "g%02d.png" % i), 600, 400, (3 * i, 90, 130))
    a = start(d)
    a.wait(lambda s: s["items"] == 80 and not s["scanning"] and s["max_scroll"] > 1000 and s["thumbs_pending"] == 0)
    a.k("click", id="Tile(0)")
    a.wait(lambda s: s["open"]["photo"]["decoded"])
    a.k("scroll", y=840, glide=True)
    time.sleep(1)
    n = drawn(3)
    check("a photo opened over a page that glides is at rest too", n <= 2, n)
    a.key(ESC)
    st = a.wait(lambda s: abs(s["scroll"] - 840) < 1, 5)
    check("the page glides on when the photo is closed", abs(st["scroll"] - 840) < 1, st["scroll"])
    a.close()


def test_long():
    """A path of more than 260 characters is one like the others."""
    d = os.path.join(ROOT, "long", *["%d %s" % (i, "x" * 60) for i in range(4)])
    raw = lambda p: "\\\\?\\" + p
    os.makedirs(raw(d))
    one = os.path.join(d, "one.png")
    check("(the path is long)", len(one) > 300, len(one))
    picture(raw(one), 400, 300, (200, 60, 60))
    picture(raw(os.path.join(d, "two.jpg")), 500, 300, (60, 200, 60))
    films = ffmpeg() is not None
    if films:
        film(os.path.join(ROOT, "f.mp4"))
        shutil.move(os.path.join(ROOT, "f.mp4"), raw(os.path.join(d, "film.mp4")))
        with open(raw(os.path.join(d, "film.srt")), "w") as o:
            o.write("1\n00:00:00,000 --> 00:00:09,000\nHello\n")
    a = start(os.path.join(ROOT, "long"))
    st = a.wait(lambda s: s["items"] == 2 + films and not s["scanning"])
    st = a.wait(lambda s: s["bitmaps"] == 2 + films, 10)
    check("its thumbnails show", st["bitmaps"] == 2 + films, (st["items"], st["bitmaps"]))
    st = a.open(one)
    ph = st["open"]["photo"]
    check("the photo opens", ph["decoded"] and ph["decoded"]["full_w"] == 400, ph)
    a.key(R)
    st = a.wait(lambda s: s["open"]["photo"]["decoded"]["full_w"] == 300 and s["open"]["photo"]["turns"] == 0, 10)
    check("and is turned in its file", ph["decoded"] and Image.open(raw(one)).size == (300, 400) and st["open"]["photo"]["turns"] == 0, st["open"]["photo"])
    if films:
        a.open(os.path.join(d, "film.mp4"))
        st = a.wait(lambda s: s["open"]["video"]["playing"] and s["open"]["video"]["frames"] > 3, 10)
        v = st["open"]["video"]
        check("the film plays", v["playing"] and v["frames"] > 3 and abs(v["dur"] - 20) < 0.5, v)
        check("with its subtitles", v["cues"] == 1, v)
        a.key(RIGHT)
        st = a.wait(lambda s: s["open"]["video"]["pos"] > 5, 5)
        check("and moves", st["open"]["video"]["pos"] > 5, st["open"]["video"])
        r = a.rects()["Seek"]
        a.k("move", x=r[0] + r[2] / 2, y=r[1] + r[3] / 2)
        st = a.wait(lambda s: s["open"]["video"]["preview"] is not None, 10)
        check("the preview above the bar shows", st["open"]["video"]["preview"] is not None, st["open"]["video"])
    a.close()


def test_film():
    """A film closed is let go; the shortest one obeys the arrows."""
    if not ffmpeg():
        return print("SKIP the films: no ffmpeg on this PC")
    d = folder("film")
    long, short = os.path.join(d, "long.mp4"), os.path.join(d, "short.mp4")
    film(long)
    film(short, secs=0.066, rate=30)
    a = start()
    a.open(long)
    a.wait(lambda s: s["open"]["video"]["playing"])
    r = a.rects()["Seek"]
    a.k("move", x=r[0] + r[2] / 2, y=r[1] + r[3] / 2)
    st = a.wait(lambda s: s["open"]["video"]["preview"] is not None, 10)
    check("(a preview showed)", st["open"]["video"]["preview"] is not None)
    a.k("back")
    ok, end = False, time.time() + 6
    while not ok and time.time() < end:
        try:
            open(long, "r+b").close()
            ok = True
        except OSError:
            time.sleep(0.2)
    check("closed, the film can be written by another program", ok)
    a.open(long)
    a.wait(lambda s: s["open"]["video"]["playing"])
    r = a.rects()["Seek"]
    a.k("move", x=r[0] + r[2] / 3, y=r[1] + r[3] / 2)
    st = a.wait(lambda s: s["open"]["video"]["preview"] is not None, 10)
    check("opened again, its preview shows again", st["open"]["video"]["preview"] is not None)
    a.open(short)
    st = a.wait(lambda s: s["open"]["video"]["loaded"], 10)
    check("(a film shorter than a tenth of a second)", 0 < st["open"]["video"]["dur"] < 0.1, st["open"]["video"])
    try:
        for vk in (LEFT, RIGHT, HOME):
            a.key(vk)
        ok = a.k("state")["open"]["path"] == short
    except (OSError, ValueError):
        ok = False
    check("Left, Right and Home do no harm to it", ok and a.alive())
    a.close()


try:
    for name in ["size", "changed", "scan", "turn", "slides", "still", "long", "film"]:
        if ONLY and name not in ONLY:
            continue
        print("--- " + name, flush=True)
        try:
            globals()["test_" + name]()
        except Exception as e:  # (one part that breaks does not hide the others)
            check(name + " goes to its end", False, repr(e))
        for a in running:
            a.close()
finally:
    for a in running:
        if a.alive():
            a.p.kill()
    shutil.rmtree("\\\\?\\" + ROOT, ignore_errors=True)
print("%d passed, %d failed" % (passed, len(failed)))
sys.exit(1 if failed else 0)
