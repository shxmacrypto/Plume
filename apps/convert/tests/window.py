"""Plume Convert's window, through the test socket (a `--features test-hook` build): a folder with its sub-folders,
the results in the same sub-folders, closing while files are converted, a time that is none, pictures made while FFmpeg is
fetched (from a server of this script).

  python apps/convert/tests/window.py <plume-convert.exe> [--shots DIR]

Makes its own media with FFmpeg's test sources in a temp folder; the window takes no focus; only the program started
here is ended. FFmpeg: PLUME_TOOLS_DIR, else the suite's tools folder (only read).
"""
import ctypes, http.server, json, os, shutil, socket, subprocess, sys, tempfile, threading, time

EXE = os.path.abspath(sys.argv[1])
SHOTS = os.path.abspath(sys.argv[sys.argv.index("--shots") + 1]) if "--shots" in sys.argv else None
TOOLS = os.environ.get("PLUME_TOOLS_DIR") or os.path.join(os.environ["LOCALAPPDATA"], "Plume", "tools")
FFMPEG = os.path.join(TOOLS, "ffmpeg.exe")
LOW = 0x00004000 | 0x08000000  # BELOW_NORMAL_PRIORITY_CLASS | CREATE_NO_WINDOW
PORT = 47653
user32 = ctypes.windll.user32
ok = fail = 0


def check(cond, what):
    global ok, fail
    ok, fail = ok + bool(cond), fail + (not cond)
    print("  ok  " if cond else "  FAIL", what, flush=True)


def make(path, *args):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    subprocess.run([FFMPEG, "-v", "error", "-y", *args, path], check=True, creationflags=LOW)


class Convert:
    def __init__(self, root, lang="en", theme="dark", **more):
        env = dict(os.environ, PLUME_CONVERT_TEST_PORT=str(PORT), PLUME_CONVERT_DIR=os.path.join(root, "data"), PLUME_CONVERT_NOACTIVATE="1",
                   PLUME_CONVERT_REG_ROOT="Software\\PlumeConvertWindowTest", PLUME_TOOLS_DIR=TOOLS, PLUME_SUITE_LANG=lang, PLUME_SUITE_THEME=theme,
                   LOCALAPPDATA=os.path.join(root, "local"), APPDATA=os.path.join(root, "roaming"))
        env.update(more)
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
        os.makedirs(SHOTS, exist_ok=True)
        time.sleep(0.3)
        picture = os.path.join(SHOTS, name + ".bmp")
        self("shot", file=picture)
        end = time.time() + 5
        while not os.path.exists(picture) and time.time() < end:
            time.sleep(0.05)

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


def times(root):
    """Trim: a text that is not a time is said, and starts nothing."""
    film = os.path.join(root, "clip.mp4")
    make(film, "-f", "lavfi", "-i", "testsrc2=s=320x240:r=25:d=4", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p")
    app = Convert(root)
    try:
        app("set", key="out_dir", value=None)
        app("set", key="hw", value=False)
        app("add", paths=[film])
        app("preset", name="trim")
        for field, bad in (("trim_start", "1h30"), ("trim_end", "2m"), ("trim_start", "1:75")):
            time.sleep(0.3)
            app("click", id='Field("%s")' % field)
            time.sleep(0.3)
            app("type", text=bad)
            app("start")
            st = app("state")
            check(st["items"][0]["state"] == "Ready" and "cannot be read" in (st["toast"] or ""), "%s %s: said, nothing starts: %s" % (field, bad, st["toast"]))
            app.shot("43-not-a-time-" + field)
            app("type", text="")
        time.sleep(0.3)
        app("click", id='Field("trim_start")')
        app("type", text="0:01")
        app("click", id='Field("trim_end")')
        app("type", text="0:03,5")
        app("start")
        st = app.wait(lambda s: s["items"][0]["state"] in ("Done", "Failed"), 60, "cut")
        check(st["items"][0]["state"] == "Done" and st["opts"]["trim_start"] == 1 and st["opts"]["trim_end"] == 3.5, "with two times it is cut: %s" % st["items"][0]["error"])
        # a text left there does not hold the other presets
        app("click", id='Field("trim_start")')
        app("type", text="1h30")
        app("add", paths=[film])
        app("preset", name="mute")
        app("start")
        st = app.wait(lambda s: s["items"][-1]["state"] in ("Done", "Failed"), 60, "muted")
        check(st["items"][-1]["state"] == "Done", "another preset does not look at them")
        app("add", paths=[film])
        app("preset", name="discord")
        app.shot("44-discord-sizes")
        ids = [h["id"] for h in app("hits")]
        app("click", id='Chip("discord", 1)')
        check('Chip("discord", 2)' in ids and app("state")["opts"]["discord_mb"] == 20, "20 MB is offered for Discord")
    finally:
        app.kill()


def without_ffmpeg(root):
    """FFmpeg is fetched for a film (slowly, then refused): the photos beside it are made at once and do not fail with it."""
    go = threading.Event()

    class Server(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(200)
            self.send_header("Content-Length", "1000")
            self.end_headers()
            self.wfile.write(b"x" * 500)
            self.wfile.flush()
            go.wait(60)
            self.wfile.write(b"x" * 500)

        def log_message(self, *a):
            pass

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Server)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    photos = [os.path.join(root, "photo %d.png" % n) for n in (1, 2)]
    for p in photos:
        make(p, "-f", "lavfi", "-i", "color=c=red:s=320x200", "-frames:v", "1")
    film = os.path.join(root, "clip.mp4")
    empty = os.path.join(root, "no tools")
    os.makedirs(empty)
    app = Convert(root, PLUME_TOOLS_DIR=empty, PLUME_TEST_FFMPEG_URL="http://127.0.0.1:%d/f.zip" % server.server_port, PLUME_TEST_FFMPEG_SHA256="0" * 64)
    try:
        app("set", key="out_dir", value=None)
        app("add", paths=[film])
        app("preset", name="phone")
        app("start")
        app("add", paths=photos)
        app("preset", name="images")
        app("opt", key="img_fmt", value="jpeg")
        app("start")
        st = app.wait(lambda s: [i["state"] for i in s["items"][1:]] == ["Done"] * 2, 30, "the photos, made meanwhile")
        check(st["items"][0]["state"] == "Waiting" and st["tools"].startswith("Installing"), "the film waits for FFmpeg, the photos are made: %s" % st["tools"])
        app.shot("45-waiting-for-ffmpeg")
        go.set()
        st = app.wait(lambda s: s["tools"].startswith("Failed"), 30, "the download is refused")
        check([i["state"] for i in st["items"]] == ["Failed", "Done", "Done"], "only the film fails: %s" % st["items"][0]["error"])
        time.sleep(1)
        check(app("state")["tools"].startswith("Failed"), "and it is not fetched again by itself")
    finally:
        go.set()
        app.kill()
        server.shutdown()


if __name__ == "__main__":
    root = tempfile.mkdtemp(prefix="plume-convert-window-")
    try:
        for part in (folders, closing, times, without_ffmpeg):
            part(root)
    finally:
        shutil.rmtree(root, ignore_errors=True)
    print("\n%d ok, %d failed" % (ok, fail))
    sys.exit(1 if fail else 0)
