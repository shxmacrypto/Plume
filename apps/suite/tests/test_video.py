"""End-to-end test of the video of the what's new screen while it is paused: each time asked for shows its picture.

    python apps/suite/tests/test_video.py <plume-suite.exe built with --features test-hook> [seeks] [pictures folder]

Run it on the invisible desktop, and on the small cores (this script puts itself there): on a slow processor the Media
Engine sometimes says it is at the time asked for and never gives its picture. The video is made here by FFmpeg (on the PATH):
twenty seconds, each of its own grey, so that a picture says which second it is. Everything else is fake and local (a server
that plays GitHub, a throwaway profile), silent, without focus. Ports 47870 (hook), 47871 (feed).
"""
import ctypes
import http.server
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time

sys.stdout.reconfigure(encoding="utf-8")
SUITE = os.path.abspath(sys.argv[1])
SEEKS = int(sys.argv[2]) if len(sys.argv) > 2 else 24
DRAGS = max(1, SEEKS // 2)
SHOTS = os.path.abspath(sys.argv[3]) if len(sys.argv) > 3 else None
PORT_UI, PORT_FEED, NEWV, VIDEO = 47870, 47871, "9.9.9", "whatsnew-9-9-9.mp4"
WORK = os.path.join(tempfile.gettempdir(), "plume-suite-video-test")
fails, passed = [], []
k32 = ctypes.WinDLL("kernel32")
k32.GetCurrentProcess.restype = ctypes.c_void_p
if os.cpu_count() == 20:  # 12 fast threads then 8 small cores
    k32.SetProcessAffinityMask(ctypes.c_void_p(k32.GetCurrentProcess()), ctypes.c_size_t(0xFF000))


def check(label, ok, extra=""):
    print(("PASS " if ok else "FAIL ") + label + ("" if ok else "   " + str(extra)[:900]), flush=True)
    (passed if ok else fails).append(label)


shutil.rmtree(WORK, ignore_errors=True)
LOCAL, ROAMING = os.path.join(WORK, "local"), os.path.join(WORK, "roaming")
DATA = os.path.join(LOCAL, "Plume", "Suite")
for d in (DATA, ROAMING, os.path.join(WORK, "app")):
    os.makedirs(d)
EXE = shutil.copy(SUITE, os.path.join(WORK, "app", "plume-suite.exe"))
MP4 = os.path.join(WORK, "greys.mp4")
subprocess.run([shutil.which("ffmpeg") or "ffmpeg", "-v", "error", "-f", "lavfi", "-i", "nullsrc=s=1920x1080:r=30:d=20,geq=lum='40+9*floor(T)':cb=128:cr=128",
                "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-g", "250", "-movflags", "+faststart", MP4], check=True, creationflags=0x08000000)
BYTES = open(MP4, "rb").read()


class Feed(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def reply(self, data, code=200, head=()):
        self.send_response(code)
        for k, v in head:
            self.send_header(k, v)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        try:
            self.wfile.write(data)
        except OSError:
            pass

    def do_GET(self):
        base = "http://127.0.0.1:%d" % PORT_FEED
        if self.path == "/releases/latest":
            return self.reply(b"", 302, [("Location", base + "/releases/tag/v" + NEWV)])
        if self.path == "/latest.json":
            return self.reply(json.dumps({"tag_name": "v" + NEWV, "html_url": base, "assets": []}).encode())
        if self.path.endswith("/whatsnew.json"):
            words = {"en": "Greys", "fr": "Des gris"}
            return self.reply(json.dumps({"schema": 1, "version": NEWV, "video": {"file": VIDEO, "title": words, "text": words},
                                          "items": [{"app": "music", "title": words, "text": words}]}).encode())
        if self.path.endswith("/" + VIDEO):
            return self.reply(BYTES)
        self.reply(b"no", 404)


server = http.server.ThreadingHTTPServer(("127.0.0.1", PORT_FEED), Feed)
server.daemon_threads = True
threading.Thread(target=server.serve_forever, daemon=True).start()
ENV = dict(os.environ, LOCALAPPDATA=LOCAL, APPDATA=ROAMING, PLUME_SUITE_LANG="en", PLUME_SUITE_THEME="dark", PLUME_SUITE_TEST_KEY="1",
           PLUME_SUITE_DESKTOP=os.path.join(WORK, "desktop"), PLUME_SUITE_TEST_PORT=str(PORT_UI), PLUME_SUITE_NOACTIVATE="1",
           PLUME_UPDATE_FEED="http://127.0.0.1:%d/latest.json" % PORT_FEED, PLUME_SUITE_FAKE_METERED="0", PLUME_SUITE_SILENT="1", PLUME_SUITE_NEWS_MS="100000")
for k in ("PLUME_SETUP_SANDBOX", "PLUME_SUITE_SOUND"):
    ENV.pop(k, None)
open(os.path.join(DATA, "whatsnew.json"), "w").write(json.dumps({"seen": "1.0.0"}))
open(os.path.join(DATA, "settings.json"), "w").write("{}")


class Ui:
    def __init__(self):
        self.p = subprocess.Popen([EXE], env=ENV)
        end = time.time() + 30
        while True:
            try:
                self.f = socket.create_connection(("127.0.0.1", PORT_UI), timeout=20).makefile("rw", encoding="utf-8")
                return
            except OSError:
                if time.time() > end or self.p.poll() is not None:
                    raise RuntimeError("no window")
                time.sleep(0.1)

    def cmd(self, c, **more):
        self.f.write(json.dumps(dict({"cmd": c}, **more)) + "\n")
        self.f.flush()
        return json.loads(self.f.readline())

    def wait(self, pred, what, timeout=20):
        end = time.time() + timeout
        while time.time() < end:
            s = self.cmd("state")
            if pred(s):
                return s
            time.sleep(0.05)
        check("waiting for " + what, False, s.get("video"))
        return s

    def second(self):
        """The second whose grey the window shows (its large view)."""
        f = os.path.join(WORK, "shot.bmp")
        if os.path.exists(f):
            os.remove(f)
        self.cmd("shot", file=f.replace("\\", "/"))
        end, b = time.time() + 10, b""
        # (it is there before it is all written)
        while len(b) < 54 or len(b) < int.from_bytes(b[2:6], "little"):
            if time.time() > end:
                raise RuntimeError("no picture of the window")
            time.sleep(0.01)
            try:
                b = open(f, "rb").read()
            except OSError:
                pass
        w, h = int.from_bytes(b[18:22], "little"), -int.from_bytes(b[22:26], "little", signed=True)
        at = 54 + (h * 3 // 10 * w + w * 3 // 10) * 4
        return round((b[at] * 219 / 255 + 16 - 40) / 9)


ui = Ui()
busy = []
if os.cpu_count() == 20:  # one small core for it, shared with programs that never rest: slow enough
    k32.SetProcessAffinityMask(ctypes.c_void_p(int(ui.p._handle)), ctypes.c_size_t(0x40000))
    busy = [subprocess.Popen([sys.executable, "-c", "import ctypes\nk = ctypes.WinDLL('kernel32'); k.GetCurrentProcess.restype = ctypes.c_void_p\n"
                              "k.SetProcessAffinityMask(ctypes.c_void_p(k.GetCurrentProcess()), ctypes.c_size_t(0x40000))\nwhile True: pass"], creationflags=0x08000000)
            for _ in range(3)]
try:
    ui.wait(lambda s: s["news"] and s["news"]["done"] and s["screen"], "the screen")
    ui.cmd("key", vk=0x20)
    ui.wait(lambda s: s["video"]["stage"] == "playing" and s["video"]["frames"] > 5, "the video", 40)
    ui.cmd("key", vk=0x46)
    ui.cmd("key", vk=0x20)
    time.sleep(1)
    s = ui.cmd("video")
    check("paused in the large view", s["stage"] == "paused" and s["large"], s)
    missed, slowest = [], 0
    for n in range(SEEKS):
        want = (n * 7 + 3) % 19
        ui.cmd("press", id="VideoSeek", fx=(want + 0.5) / 20)
        t = time.time()
        while time.time() - t < 20 and ui.second() != want:
            time.sleep(0.05)
        got = ui.second()
        if got != want:
            missed.append((want, got))
        else:
            slowest = max(slowest, time.time() - t)
        time.sleep(0.2)
    check("paused, each time asked for shows its picture (%d times)" % SEEKS, not missed, missed)
    print("   %d of %d without their picture, slowest %.2f s" % (len(missed), SEEKS, slowest))
    check("and the video is still paused", ui.cmd("video")["stage"] == "paused", ui.cmd("video"))
    # a drag of the seek bar, held: the picture follows, and the late one of a time passed by is not the last
    missed = []
    for n in range(DRAGS):
        way = list(range(2, 13)) if n % 2 == 0 else list(range(17, 5, -1))
        ui.cmd("press", id="VideoSeek", fx=(way[0] + 0.5) / 20, hold=True)
        for k in way[1:]:
            ui.cmd("move", id="VideoSeek", fx=(k + 0.5) / 20)
            time.sleep(0.05)
        t = time.time()
        while time.time() - t < 20 and ui.second() != way[-1]:
            time.sleep(0.05)
        if ui.second() != way[-1]:
            missed.append((way[-1], ui.second()))
        ui.cmd("release")
    check("a drag that stops shows where it stopped, before it is let go (%d times)" % DRAGS, not missed, missed)
    # at rest, paused: nothing is drawn any more
    time.sleep(3)
    a = ui.cmd("video")["frames"]
    time.sleep(2)
    check("at rest, nothing more is drawn", ui.cmd("video")["frames"] == a)
    # to the end, back, and playing again
    ui.cmd("key", vk=0x24)
    t = time.time()
    while time.time() - t < 20 and ui.second() != 0:
        time.sleep(0.05)
    check("Home: the first picture", ui.second() == 0, ui.second())
    ui.cmd("key", vk=0x20)
    s = ui.wait(lambda s: s["video"]["stage"] == "playing" and s["video"]["position"] > 1.2, "playing again")
    check("played again, it goes on from there", ui.second() in (1, 2), ui.second())
    if SHOTS:
        os.makedirs(SHOTS, exist_ok=True)
        ui.cmd("shot", file=os.path.join(SHOTS, "video-large.bmp").replace("\\", "/"))
        time.sleep(0.5)
finally:
    ui.p.terminate()
    for b in busy:
        b.kill()
    server.shutdown()
print("ALL %d PASS" % len(passed) if not fails else "%d passed, FAILED: " % len(passed) + ", ".join(fails))
sys.exit(1 if fails else 0)
