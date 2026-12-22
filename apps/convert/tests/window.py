"""Plume Convert's window, through the test socket (a `--features test-hook` build): a folder with its sub-folders,
the results in the same sub-folders, closing while files are converted.

  python apps/convert/tests/window.py <plume-convert.exe> [--shots DIR]

Makes its own media with FFmpeg's test sources in a temp folder; the window takes no focus; only the program started
here is ended. FFmpeg: PLUME_TOOLS_DIR, else the suite's tools folder (only read). Screenshots need Pillow.
"""
import ctypes, json, os, shutil, socket, struct, subprocess, sys, tempfile, time
from ctypes import wintypes

EXE = os.path.abspath(sys.argv[1])
SHOTS = os.path.abspath(sys.argv[sys.argv.index("--shots") + 1]) if "--shots" in sys.argv else None
TOOLS = os.environ.get("PLUME_TOOLS_DIR") or os.path.join(os.environ["LOCALAPPDATA"], "Plume", "tools")
FFMPEG = os.path.join(TOOLS, "ffmpeg.exe")
LOW = 0x00004000 | 0x08000000  # BELOW_NORMAL_PRIORITY_CLASS | CREATE_NO_WINDOW
PORT = 47653
user32, gdi32 = ctypes.windll.user32, ctypes.windll.gdi32
user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
ok = fail = 0


def check(cond, what):
    global ok, fail
    ok, fail = ok + bool(cond), fail + (not cond)
    print("  ok  " if cond else "  FAIL", what, flush=True)


def make(path, *args):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    subprocess.run([FFMPEG, "-v", "error", "-y", *args, path], check=True, creationflags=LOW)


class Convert:
    def __init__(self, root, lang="en", theme="dark"):
        env = dict(os.environ, PLUME_CONVERT_TEST_PORT=str(PORT), PLUME_CONVERT_DIR=os.path.join(root, "data"), PLUME_CONVERT_NOACTIVATE="1",
                   PLUME_CONVERT_REG_ROOT="Software\\PlumeConvertWindowTest", PLUME_TOOLS_DIR=TOOLS, PLUME_SUITE_LANG=lang, PLUME_SUITE_THEME=theme,
                   LOCALAPPDATA=os.path.join(root, "local"), APPDATA=os.path.join(root, "roaming"))
        self.proc = subprocess.Popen([EXE], env=env, creationflags=0x00004000)
        for _ in range(150):
            try:
                self.s = socket.create_connection(("127.0.0.1", PORT), timeout=60)
                break
            except OSError:
                time.sleep(0.1)
        self.f = self.s.makefile("rw", encoding="utf-8", newline="\n")

    def __call__(self, cmd, **k):
        self.f.write(json.dumps(dict(k, cmd=cmd)) + "\n")
        self.f.flush()
        return json.loads(self.f.readline())

    def wait(self, cond, secs=60, what=""):
        end = time.time() + secs
        while time.time() < end:
            st = self("state")
            if cond(st):
                return st
            time.sleep(0.15)
        raise SystemExit("timed out: " + what)

    def shot(self, name):
        if not SHOTS:
            return
        from PIL import Image
        os.makedirs(SHOTS, exist_ok=True)
        self("repaint")
        time.sleep(0.5)
        hw, r = wintypes.HWND(self("state")["hwnd"]), wintypes.RECT()
        user32.GetWindowRect(hw, ctypes.byref(r))
        w, h = r.right - r.left, r.bottom - r.top
        user32.GetWindowDC.restype = gdi32.CreateCompatibleDC.restype = wintypes.HDC
        gdi32.CreateCompatibleBitmap.restype = wintypes.HBITMAP
        dc = user32.GetWindowDC(hw)
        m = gdi32.CreateCompatibleDC(wintypes.HDC(dc))
        b = gdi32.CreateCompatibleBitmap(wintypes.HDC(dc), w, h)
        gdi32.SelectObject(wintypes.HDC(m), wintypes.HBITMAP(b))
        user32.PrintWindow(hw, wintypes.HDC(m), 2)
        bi = struct.pack("IiiHHIIiiII", 40, w, -h, 1, 32, 0, 0, 0, 0, 0, 0)
        buf = ctypes.create_string_buffer(w * h * 4)
        gdi32.GetDIBits(wintypes.HDC(m), wintypes.HBITMAP(b), 0, h, buf, bi, 0)
        gdi32.DeleteObject(wintypes.HBITMAP(b))
        gdi32.DeleteDC(wintypes.HDC(m))
        user32.ReleaseDC(hw, wintypes.HDC(dc))
        Image.frombuffer("RGB", (w, h), buf.raw, "raw", "BGRX", 0, 1).save(os.path.join(SHOTS, name + ".png"))

    def ended(self, secs=15):
        try:
            self.proc.wait(secs)
            return True
        except subprocess.TimeoutExpired:
            return False

    def kill(self):
        if self.proc.poll() is None:
            self.proc.kill()
            self.proc.wait(10)


def files(root):
    return sorted(os.path.relpath(os.path.join(d, f), root).replace("\\", "/") for d, _, fs in os.walk(root) for f in fs)


def folders(root):
    src, out = os.path.join(root, "Holidays"), os.path.join(root, "Results")
    os.makedirs(out)
    red = ("-f", "lavfi", "-i", "color=c=red:s=320x200", "-frames:v", "1")
    for p in ("a.png", "2025/b.png", "2025/Paris/c.png"):
        make(os.path.join(src, p), *red)
    open(os.path.join(src, "2025", "notes.txt"), "w").write("not a picture")
    empty = os.path.join(root, "Papers")
    os.makedirs(empty)
    open(os.path.join(empty, "letter.txt"), "w").write("nothing for Convert")
    app = Convert(root)
    try:
        app("add", paths=[empty])
        st = app.wait(lambda s: s["toast"], 10, "the empty folder is said")
        check("No video" in st["toast"] and not st["items"], "a folder without media says so: " + st["toast"])
        app("add", paths=[src])
        st = app.wait(lambda s: len(s["items"]) == 3, 15, "the folder's files")
        check([(os.path.basename(i["src"]), (i["sub"] or "").replace("\\", "/")) for i in st["items"]] == [("a.png", "Holidays"), ("b.png", "Holidays/2025"), ("c.png", "Holidays/2025/Paris")],
              "sub-folders too, the text left out: %s" % [(i["src"], i["sub"]) for i in st["items"]])
        app("set", key="out_dir", value=out)
        app("preset", name="images")
        app("opt", key="img_fmt", value="jpeg")
        app.shot("40-folder-added")
        app("start")
        st = app.wait(lambda s: all(i["state"] in ("Done", "Failed") for i in s["items"]), 60, "converted")
        check(all(i["state"] == "Done" for i in st["items"]), "all converted: %s" % [i["error"] for i in st["items"]])
        got = files(out)
        check(got == ["Holidays/2025/Paris/c (converted).jpg", "Holidays/2025/b (converted).jpg", "Holidays/a (converted).jpg"], "the results in the same folders: %s" % got)
        app.shot("41-folder-done")
        check(app("close")["asks"] is False, "nothing running: it closes without a question")
    finally:
        app.kill()


def closing(root):
    film = os.path.join(root, "long film.mp4")
    make(film, "-f", "lavfi", "-i", "testsrc2=s=1920x1080:r=30:d=40", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p")
    app = Convert(root, "de", "light")
    try:
        app("set", key="out_dir", value=None)
        app("set", key="hw", value=False)
        app("add", paths=[film])
        app("preset", name="smaller")
        app("start")
        st = app.wait(lambda s: s["running"] is not None and s["items"][0]["frac"] > 0, 120, "running")
        check(st["awake"] == 1, "the PC is kept awake while it converts")
        user32.PostMessageW(st["hwnd"], 0x0010, 0, 0)
        app.wait(lambda s: s["ask"], 10, "the question")
        check(app.proc.poll() is None, "closing while converting asks first")
        app.shot("42-closing-light-german")
        app("click", id="Ask(false)")
        st = app("state")
        check(not st["ask"] and st["running"] is not None, "Keep converting goes on")
        app("cancel")
        st = app.wait(lambda s: s["running"] is None, 20, "cancelled")
        check(st["awake"] == 0, "and lets the PC sleep once it is over")
        app("retry", id=st["items"][0]["id"])
        app.wait(lambda s: s["running"] is not None and s["items"][0]["frac"] > 0, 120, "running again")
        app("close")
        try:
            app("click", id="Ask(true)")
        except (OSError, ValueError):
            pass
        check(app.ended(), "Stop and close closes")
        check([f for f in os.listdir(root) if f.startswith("long film")] == ["long film.mp4"], "nothing half made is left")
    finally:
        app.kill()


if __name__ == "__main__":
    root = tempfile.mkdtemp(prefix="plume-convert-window-")
    try:
        folders(root)
        closing(root)
    finally:
        shutil.rmtree(root, ignore_errors=True)
    print("\n%d ok, %d failed" % (ok, fail))
    sys.exit(1 if fail else 0)
