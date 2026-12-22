# -*- coding: utf-8 -*-
"""Plume Media end to end: the timeline in proportions, a selection (Ctrl, Shift, keyboard), copy, favorites together,
the Recycle Bin (a folder of the test build), the strip under a photo, a list kept by an older version, the search, a
folder out of reach, quick steps from photo to photo, a turned picture, a film that keeps the screen on (needs ffmpeg).

    cargo build --profile fast -p plume-media --features test-hook
    python apps/media/tests/e2e.py <plume-media.exe> [--port 47771] [--shots <folder>] [--lang en] [--theme dark]

Everything in a temporary folder; no sound, no focus, no real library, registry, clipboard nor Recycle Bin."""
import ctypes, json, os, shutil, socket, struct, subprocess, sys, tempfile, time, zlib
from ctypes import wintypes as wt

sys.stdout.reconfigure(encoding="utf-8")
EXE = os.path.abspath(sys.argv[1])
arg = lambda name, other: sys.argv[sys.argv.index(name) + 1] if name in sys.argv else other
SHOTS, LANG, THEME = arg("--shots", None), arg("--lang", "en"), arg("--theme", "dark")
PORT = int(sys.argv[sys.argv.index("--port") + 1]) if "--port" in sys.argv else 47771
ROOT = tempfile.mkdtemp(prefix="plume-media-e2e-")
PICS, DATA, USB = os.path.join(ROOT, "Pictures"), os.path.join(ROOT, "data"), os.path.join(ROOT, "usb")
u32, g32 = ctypes.windll.user32, ctypes.windll.gdi32
u32.GetDC.restype = g32.CreateCompatibleDC.restype = g32.CreateCompatibleBitmap.restype = ctypes.c_void_p
u32.GetDC.argtypes = [ctypes.c_void_p]
u32.ReleaseDC.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
u32.PrintWindow.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_uint]
g32.CreateCompatibleDC.argtypes = g32.DeleteDC.argtypes = g32.DeleteObject.argtypes = [ctypes.c_void_p]
g32.CreateCompatibleBitmap.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_int]
g32.SelectObject.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
g32.GetDIBits.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_uint, ctypes.c_uint, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_uint]
passed, failed = 0, []


def check(label, ok, found=""):
    global passed
    if ok:
        passed += 1
        print("PASS " + label, flush=True)
    else:
        failed.append(label)
        print("FAIL %s   %s" % (label, found), flush=True)


def png(path, w, h, rgb, when):
    raw = (b"\0" + bytes(rgb) * w) * h
    def chunk(kind, body): return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))
    with open(path, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))
    os.utime(path, (when, when))


class App:
    def __init__(self):
        env = {k: v for k, v in os.environ.items() if not k.startswith("PLUME_")}
        env.update(LOCALAPPDATA=os.path.join(ROOT, "local"), APPDATA=os.path.join(ROOT, "roaming"), PLUME_MEDIA_DIR=DATA, PLUME_MEDIA_LIBRARY=PICS + ";" + USB,
                   PLUME_MEDIA_REG_ROOT=r"Software\PlumeSuiteTest\MediaClasses", PLUME_MEDIA_NOACTIVATE="1", PLUME_MEDIA_MUTE="1",
                   PLUME_MEDIA_TEST_PORT=str(PORT), PLUME_SUITE_LANG=LANG, PLUME_SUITE_THEME=THEME)
        self.p = subprocess.Popen([EXE], env=env)
        for _ in range(150):
            try:
                self.s = socket.create_connection(("127.0.0.1", PORT), timeout=30)
                break
            except OSError:
                time.sleep(0.1)
        self.f = self.s.makefile("rw", encoding="utf-8", newline="\n")

    def k(self, cmd, **more):
        self.f.write(json.dumps({"cmd": cmd, **more}) + "\n")
        self.f.flush()
        return json.loads(self.f.readline())

    def wait(self, test, secs=15):
        end = time.time() + secs
        while True:
            st = self.k("state")
            if test(st) or time.time() > end:
                return st
            time.sleep(0.1)

    def rects(self):
        return {h["id"]: h["rect"] for h in self.k("hits")}

    def shot(self, name):
        if not SHOTS:
            return
        from PIL import Image
        os.makedirs(SHOTS, exist_ok=True)
        time.sleep(0.9)
        h, r = ctypes.c_void_p(self.k("state")["hwnd"]), wt.RECT()
        u32.GetWindowRect(h, ctypes.byref(r))
        w, hh = r.right - r.left, r.bottom - r.top
        dc = u32.GetDC(h)
        mem, bmp = g32.CreateCompatibleDC(dc), g32.CreateCompatibleBitmap(dc, w, hh)
        g32.SelectObject(mem, bmp)
        u32.PrintWindow(h, mem, 2)
        buf = ctypes.create_string_buffer(w * hh * 4)
        n = lambda v, k: v.to_bytes(k, "little", signed=True)
        head = ctypes.create_string_buffer(n(40, 4) + n(w, 4) + n(-hh, 4) + n(1, 2) + n(32, 2) + bytes(24))
        g32.GetDIBits(mem, bmp, 0, hh, buf, head, 0)
        Image.frombuffer("RGBA", (w, hh), buf, "raw", "BGRA", 0, 1).convert("RGB").save(os.path.join(SHOTS, "%s-%s-%s.png" % (name, THEME, LANG)))
        g32.DeleteObject(bmp)
        g32.DeleteDC(mem)
        u32.ReleaseDC(h, dc)

    def size(self, w, h):
        """(no move, no activation)"""
        u32.SetWindowPos(ctypes.c_void_p(self.k("state")["hwnd"]), None, 0, 0, w, h, 0x0002 | 0x0004 | 0x0010)

    def close(self):
        ctypes.windll.user32.PostMessageW(ctypes.c_void_p(self.k("state")["hwnd"]), 0x0010, 0, 0)
        try:
            self.p.wait(10)
        except subprocess.TimeoutExpired:
            self.p.kill()


a = None
try:
    os.makedirs(PICS)
    SIZES = [(300, 200), (200, 300), (300, 300), (600, 200), (300, 200), (240, 320), (320, 240), (300, 200)]
    base = 1_790_000_000
    names = []
    for i in range(24):
        w, h = SIZES[i % 8]
        names.append("p%02d.png" % i)
        png(os.path.join(PICS, names[-1]), w, h, ((i * 37) % 256, (i * 91) % 256, 120), base - i * 3600)
    a = App()
    st = a.wait(lambda s: s["items"] == 24 and not s["scanning"])
    check("the library has every picture", st["items"] == 24, st["items"])
    r = a.rects()
    shapes = [r["Tile(%d)" % i] for i in range(4)]
    ratio = [q[2] / q[3] for q in shapes]
    check("pictures keep their proportions", all(abs(ratio[i] - max(0.56, min(2.6, SIZES[i][0] / SIZES[i][1]))) < 0.05 for i in range(3)), ratio)

    # a selection
    a.k("click", id="Tile(2)", ctrl=True)
    a.k("click", id="Tile(5)", shift=True)
    st = a.k("state")
    check("Ctrl then Shift select a range", [os.path.basename(p) for p in st["selected"]] == names[2:6], st["selected"])
    a.k("click", id="Tile(3)")
    st = a.k("state")
    check("a click takes one out while selecting, and opens nothing", len(st["selected"]) == 3 and st["open"] is None, st["selected"])
    a.k("click", id="SelCopy")
    clip = open(os.path.join(DATA, "test-clipboard.txt"), encoding="utf-8").read().split("\n")
    check("Copy takes the three files, in order", [os.path.basename(p) for p in clip] == ["p02.png", "p04.png", "p05.png"], clip)
    a.k("click", id="SelFav")
    st = a.k("state")
    check("the star goes on the three together", st["favorites"] == 3 and not st["selected"], st["favorites"])
    a.k("key", vk=0x41, ctrl=True)
    check("Ctrl+A selects everything", len(a.k("state")["selected"]) == 24)
    a.k("key", vk=0x1B)
    check("Esc clears the selection", not a.k("state")["selected"])

    # the Recycle Bin
    a.k("click", id="Tile(0)", ctrl=True)
    a.k("click", id="Tile(1)")
    a.k("key", vk=0x2E)
    st = a.k("state")
    check("Delete asks first", st["deleting"] == 2 and os.path.exists(os.path.join(PICS, names[0])), st["deleting"])
    a.k("click", id="Tile(7)")
    check("the page behind the question is out of reach", len(a.k("state")["selected"]) == 2)
    a.k("click", id="Delete(false)")
    check("Cancel leaves the files", os.path.exists(os.path.join(PICS, names[0])) and a.k("state")["deleting"] is None)
    a.k("click", id="SelDelete")
    a.k("click", id="Delete(true)")
    st = a.wait(lambda s: s["items"] == 22)
    gone = sorted(os.listdir(os.path.join(DATA, "test-bin")))
    check("two files left the folder and the timeline", st["items"] == 22 and gone == names[:2] and not st["selected"], (st["items"], gone))

    # in the viewer: the next one takes the place of the one deleted
    a.k("click", id="Tile(3)")
    st = a.wait(lambda s: s["open"] and s["open"]["photo"]["decoded"])
    check("a click opens the photo", st["open"]["path"].endswith("p05.png") and st["open"]["of"] == 22, st["open"])
    r = a.rects()
    check("the strip shows its neighbours", all("Strip(%d)" % i in r for i in (0, 3, 6)), [k for k in r if k.startswith("Strip")])
    a.k("click", id="Strip(6)")
    st = a.k("state")
    check("a thumbnail of the strip goes to its photo", st["open"]["pos"] == 6, st["open"]["pos"])
    a.k("key", vk=0x54)
    st2 = a.k("state")
    check("T hides the strip", "Strip(6)" not in a.rects() and not st2["settings"]["strip"])
    a.k("key", vk=0x54)
    a.k("key", vk=0x2E)
    a.k("key", vk=0x0D)
    st = a.wait(lambda s: s["items"] == 21)
    check("deleted from the viewer: the next photo shows", st["items"] == 21 and st["open"]["path"].endswith("p09.png") and st["open"]["of"] == 21, st["open"]["path"])
    a.k("key", vk=0x1B)
    a.close()

    # the list as 1.9 wrote it (no proportions): read, and completed by the scan
    f = os.path.join(DATA, "library.tsv")
    lines = [l.split("\t") for l in open(f, encoding="utf-8").read().splitlines()]
    check("the list kept has the proportions", all(len(l) == 8 and float(l[5]) > 0 for l in lines), lines[:1])
    with open(f, "w", encoding="utf-8", newline="\n") as o:
        o.write("".join("\t".join(l[:5]) + "\n" for l in lines))
    a = App()
    st = a.wait(lambda s: s["items"] == 21 and not s["scanning"])
    r = a.rects()
    check("a list of an older version opens and is completed", st["items"] == 21 and len({round(r["Tile(%d)" % i][2] / r["Tile(%d)" % i][3], 1) for i in range(5)}) > 2)
    check("favorites are still there", st["favorites"] == 3, st["favorites"])

    # the search
    a.k("key", vk=0x46, ctrl=True)
    a.k("type", text="P09")
    st = a.k("state")
    check("Ctrl+F finds a name, whatever its case", st["searching"] and st["list"] == 1 and st["items"] == 21, (st["searching"], st["list"]))
    a.shot("search")
    a.size(720, 480)
    a.shot("search-narrow")
    a.size(1240, 800)
    a.k("click", id="Tile(0)")
    st = a.wait(lambda s: s["open"])
    check("what was found opens", st["open"]["path"].endswith("p09.png") and st["open"]["of"] == 1, st["open"])
    a.k("key", vk=0x1B)
    a.k("key", vk=0x46, ctrl=True)
    a.k("type", text={"en": "september 2026", "fr": "septembre 2026", "de": "september 2026"}[LANG])
    check("a month and a year are found", a.k("state")["list"] == 21, a.k("state")["list"])
    a.k("type", text="nowhere")
    st = a.k("state")
    check("nothing found offers to clear the search", st["list"] == 0 and "SearchClear" in a.rects())
    a.shot("search-nothing")
    a.k("click", id="SearchClear")
    st = a.k("state")
    check("the search cleared, everything is back", st["list"] == 21 and st["query"] == "", (st["list"], st["query"]))

    # a disk unplugged (here: a folder nobody may read)
    os.makedirs(USB)
    for i in range(3):
        png(os.path.join(USB, "u%d.png" % i), 300, 200, (200, 60 * i, 40), base + 3600 * (i + 1))
    a.k("key", vk=0x74)
    st = a.wait(lambda s: s["items"] == 24 and not s["scanning"])
    check("F5 finds what was added", st["items"] == 24 and st["away"] == 0, st["items"])
    me = "*" + subprocess.run(["whoami", "/user", "/fo", "csv", "/nh"], capture_output=True, text=True).stdout.strip().split(",")[-1].strip('"')
    subprocess.run(["icacls", USB, "/deny", me + ":(RD)"], capture_output=True, check=True)
    try:
        a.k("key", vk=0x74)
        st = a.wait(lambda s: s["away"] == 3 and not s["scanning"])
        a.shot("away")
        check("a folder out of reach keeps its photos", st["items"] == 24 and st["away"] == 3, (st["items"], st["away"]))
    finally:
        subprocess.run(["icacls", USB, "/remove:d", me], capture_output=True, check=True)
    a.k("key", vk=0x74)
    st = a.wait(lambda s: s["away"] == 0 and not s["scanning"])
    check("back in reach, they are as before", st["items"] == 24 and st["away"] == 0, (st["items"], st["away"]))
    shutil.rmtree(USB)
    a.k("key", vk=0x74)
    st = a.wait(lambda s: s["items"] == 21 and not s["scanning"])
    check("a folder really deleted leaves the library", st["items"] == 21, st["items"])

    # quick steps, and a picture turned
    a.k("click", id="Tile(0)")
    a.wait(lambda s: s["open"] and s["open"]["photo"]["decoded"])
    for _ in range(50):
        a.k("key", vk=0x27)
    st = a.wait(lambda s: s["open"]["photo"]["decoded"])
    check("fifty quick steps: the last photo shows, few were decoded at once", st["open"]["pos"] == 50 % 21 and st["most_decodes"] <= 3, (st["open"]["pos"], st["most_decodes"]))
    a.k("key", vk=0x24)
    a.k("key", vk=0x27)
    st = a.wait(lambda s: s["open"]["pos"] == 1 and s["open"]["photo"]["decoded"])
    was = st["open"]["photo"]["decoded"]
    a.k("key", vk=0x52)
    st = a.wait(lambda s: s["open"]["photo"]["decoded"] and s["open"]["photo"]["decoded"]["full_w"] == was["full_h"] and s["open"]["photo"]["written"] % 4 == s["open"]["photo"]["turns"] % 4)
    check("R turns the file", st["open"]["photo"]["decoded"]["full_w"] == was["full_h"] != was["full_w"], st["open"]["photo"])
    a.k("key", vk=0x1B)
    shape = a.rects()["Tile(1)"]
    want = max(0.56, min(2.6, was["full_h"] / was["full_w"]))
    check("its thumbnail takes its new proportions", abs(shape[2] / shape[3] - want) < 0.06, (shape, want))
    a.close()
    a = App()
    st = a.wait(lambda s: s["items"] == 21 and not s["scanning"])
    shape = a.rects()["Tile(1)"]
    check("and keeps them after a restart", abs(shape[2] / shape[3] - want) < 0.06, (shape, want))

    # a film
    every = [os.path.join(d, "ffmpeg.exe") for d in os.environ["PATH"].split(os.pathsep)]
    ff = next((f for f in every if os.path.isfile(f) and b"lavfi" in subprocess.run([f, "-hide_banner", "-devices"], capture_output=True).stdout), None)
    if ff:
        film = os.path.join(PICS, "film.mp4")
        subprocess.run([ff, "-v", "error", "-f", "lavfi", "-i", "testsrc=s=320x180:r=25:d=20", "-c:v", "libx264", "-pix_fmt", "yuv420p", film], check=True)
        with open(os.path.join(PICS, "film.en.vtt"), "w", encoding="utf-8") as o:
            o.write("WEBVTT\n\nfirst\n00:00.000 --> 00:19.000\n<i>Fish &amp; chips</i>\n")
        a.k("open", path=film)
        st = a.wait(lambda s: s["open"] and s["open"]["video"] and s["open"]["video"]["playing"])
        st = a.wait(lambda s: s["screen_held"])
        check("a film that plays keeps the screen on", st["screen_held"] and st["open"]["video"]["playing"], st["open"])
        check("the subtitles of a .vtt show", st["open"]["video"]["cues"] == 1 and st["open"]["video"]["sub"] == 0, st["open"]["video"])
        a.k("key", vk=0x48)
        a.k("key", vk=0x48)
        a.k("key", vk=0x47)
        st = a.k("state")
        check("H and G move them half a second", st["open"]["video"]["sub_delay"] == 0.5 and "+500" in st["toast"], (st["open"]["video"]["sub_delay"], st["toast"]))
        a.k("key", vk=0x20)
        a.shot("subtitles")
        a.k("click", id="Subs")
        a.shot("subtitles-menu")
        a.k("key", vk=0x1B)
        st = a.wait(lambda s: not s["screen_held"])
        check("in pause it no longer does", not st["screen_held"] and not st["open"]["video"]["playing"])
        a.k("key", vk=0x20)
        a.wait(lambda s: s["screen_held"])
        a.k("key", vk=0x1B)
        st = a.wait(lambda s: not s["screen_held"])
        check("nor once closed", not st["screen_held"] and st["open"] is None)
        a.k("go", page="settings")
        a.k("scroll", y=100000)
        a.shot("settings-end")
    else:
        print("SKIP the film: no ffmpeg on this PC")
finally:
    if a and a.p.poll() is None:
        a.close()
    shutil.rmtree(ROOT, ignore_errors=True)
print("%d passed, %d failed" % (passed, len(failed)))
sys.exit(1 if failed else 0)
