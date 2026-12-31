"""Snap used for a while without being closed: made-up screens in HDR give the same captures and videos as ordinary ones,
captures are made during a recording, and many recordings in a row leave nothing behind in the program.
    python apps\\snap\\tests\\ui\\test_long.py [recordings in a row]        (see ctl.py)"""
import ctypes, os, re, shutil, subprocess, sys, time
from ctypes import wintypes
from ctl import App, check, end, forget_registry

COUNT = int(sys.argv[1]) if len(sys.argv) > 1 else 25
AREA = ((5200, 5200), (5842, 5562))
sys.argv = sys.argv[:1]


def png(path):
    """(width, height, its pixels) of a PNG, read by ffmpeg."""
    out = subprocess.run(["ffmpeg", "-v", "error", "-i", path, "-f", "rawvideo", "-pix_fmt", "rgb24", "-"], capture_output=True).stdout
    return out


def frame(path, at, w, when="0.8"):
    """One pixel per place of `at`, in the picture of a video at that moment."""
    out = subprocess.run(["ffmpeg", "-v", "error", "-ss", when, "-i", path, "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"], capture_output=True).stdout
    return [tuple(out[(y * w + x) * 3:(y * w + x) * 3 + 3]) for x, y in at], out


def new(a, before, secs=30):
    f = a.until(lambda: [x for x in a.saved() if x not in before] if not any(".tmp" in x for x in a.saved()) else None, secs)
    return f and f[0]


def save(a):
    before = a.saved()
    a.freeze()
    a.drag(*AREA)
    a("press", id="Save")
    return new(a, before)


def film(a, secs):
    before = a.saved()
    a.freeze("--record")
    a.drag(*AREA)
    a("press", id="Start")
    if not a.until(lambda: a("state")["recording"], 20):
        return None
    # (from its first picture: getting ready takes a moment)
    a.until(lambda: (a("state")["recording"] or {"secs": 9})["secs"] >= secs, 20)
    a("ask", args=["--stop"])
    f = new(a, before)
    a.until(lambda: not a("state")["recording"], 10)
    return f


def weight(pid):
    """(handles, threads, private memory in MB) of a process."""
    class Memory(ctypes.Structure):
        _fields_ = [("cb", wintypes.DWORD), ("faults", wintypes.DWORD)] + [(n, ctypes.c_size_t) for n in ("peak", "work", "a", "b", "c", "d", "page", "peakpage", "private")]
    k, p = ctypes.WinDLL("kernel32"), ctypes.WinDLL("psapi")
    k.OpenProcess.restype = wintypes.HANDLE
    h = wintypes.HANDLE(k.OpenProcess(0x1000 | 0x10, False, pid))
    n, m = wintypes.DWORD(), Memory(cb=ctypes.sizeof(Memory))
    k.GetProcessHandleCount(h, ctypes.byref(n))
    p.GetProcessMemoryInfo(h, ctypes.byref(m), m.cb)
    k.CloseHandle(h)
    return n.value, round(m.private / 1048576)


here = shutil.which("ffmpeg")
# the middle of each colour of the made-up recorded screen: red, green, blue, nearly black (the white bar passes over them)
PLACES = [(100, 180), (320, 180), (540, 90), (540, 270)]
stills, films = {}, {}
for name, env in (("ordinary", {}), ("hdr", {"PLUME_SNAP_HDR": "2.5"}), ("hdr memory", {"PLUME_SNAP_HDR": "2.5", "PLUME_SNAP_RECORD_PATH": "memory"})):
    forget_registry()
    a = App(env=env)
    try:
        f = save(a)
        if check("%s: a capture is saved" % name, bool(f), a("card")) and here:
            stills[name] = png(f)
        f = film(a, 2)
        if check("%s: a video is saved" % name, bool(f), a("card")) and here:
            films[name] = frame(f, PLACES, 642)
    finally:
        a.close()
        a.clean()
        forget_registry()
if here:
    for name in ("hdr", "hdr memory"):
        check("%s: the capture is the ordinary one, to the pixel" % name, len(stills["ordinary"]) == 642 * 362 * 3 and stills.get(name) == stills["ordinary"])
        got = films.get(name, ([], b""))
        near = lambda p, q: all(abs(x - y) <= 6 for x, y in zip(p, q))
        want = [(220, 40, 40), (60, 180, 60), (40, 80, 220), (30, 30, 30)]
        same = sum(near(p, q) or near(p, (255, 255, 255)) for p, q in zip(got[0], want))
        check("%s: the video has the colours of the screen" % name, len(got[0]) == 4 and same == 4, (got[0], films["ordinary"][0]))
        check("%s: what shines is white" % name, any(near(got[1][i:i + 3], (255, 255, 255)) for i in range(180 * 642 * 3, 181 * 642 * 3, 3)))

forget_registry()
a = App()
try:
    # ---- captures during a recording ----
    before = a.saved()
    a.freeze("--record")
    a.drag(*AREA)
    a("press", id="Start")
    check("it records", a.until(lambda: a("state")["recording"], 20))
    a.freeze()
    a.drag((5300, 5250), (5700, 5550))
    b = a("stage")["buttons"]
    check("no Record button while one is going", "Record" not in b and "Save" in b, b)
    a("press", id="Save")
    f = new(a, before)
    check("a capture is saved meanwhile", bool(f) and f.endswith(".png"), f)
    check("and the recording goes on", a("state")["recording"], a("card"))
    n = a.saved()
    a("ask", args=["--stop"])
    f = new(a, n)
    check("the video is saved too", bool(f) and f.endswith(".mp4"), f)
    a.until(lambda: not a("state")["recording"], 10)
    a.freeze()
    a.drag(*AREA)
    check("the Record button is back", "Record" in a("stage")["buttons"], a("stage")["buttons"])
    a("stage_key", vk=0x1B); a("stage_key", vk=0x1B)
    a.until(lambda: not a.windows("over"), 5)

    # ---- stopped as soon as it starts ----
    for i in range(6):
        n = a.saved()
        a.freeze("--record")
        a.drag(*AREA)
        a("press", id="Start")
        a.until(lambda: a("state")["recording"], 20)
        time.sleep(i * 0.15)
        a("ask", args=["--stop"])
        f = new(a, n, 10)
        if not check("stopped %.2f s after its start: a video all the same" % (i * 0.15), bool(f), a("card")):
            break
        if here:
            check("with a picture in it", len(frame(f, PLACES, 642, "0")[1]) == 642 * 362 * 3)
        a.until(lambda: not a("state")["recording"], 10)

    # ---- many in a row ----
    first, lost = None, 0
    for i in range(COUNT):
        if not (film(a, 1) and save(a)):
            lost += 1
        if i == 4:
            time.sleep(1)
            first = weight(a.p.pid)
        if a.p.poll() is not None:
            break
    check("%d recordings and captures in a row, all saved" % COUNT, a.p.poll() is None and lost == 0, (a.p.poll(), lost))
    time.sleep(2)
    last = weight(a.p.pid)
    print("     handles, private MB: after 5: %s, after %d: %s" % (first, COUNT, last))
    # (the graphics driver keeps a few handles for each recording; through the memory there are none)
    check("nothing piles up", first and last[0] < first[0] + 40 + 4 * COUNT and last[1] < first[1] + 120, (first, last))
    names = [os.path.basename(x) for x in a.saved()]
    check("one name each", len(names) == 2 * COUNT + 8 and all(re.match(r"Plume Snap \d{4}-", x) for x in names), len(names))
finally:
    a.close()
    check("it quits by itself", a.p.returncode == 0, a.p.returncode)
    a.clean()
    forget_registry()
end()
