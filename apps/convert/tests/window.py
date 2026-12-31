"""Plume Convert's window, through the test socket (a `--features test-hook` build): a folder with its sub-folders,
the results in the same sub-folders, closing while files are converted, a time that is none, the film "Trim" shows, pictures made while FFmpeg is
fetched (from a server of this script), a photo that waits for it, a long afternoon of work, the dates kept.

  python apps/convert/tests/window.py <plume-convert.exe> [--shots DIR] [--only folders,times]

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
        # an end before the start: said there too, at once
        app("click", id='Field("trim_start")')
        app("type", text="0:03")
        app("click", id='Field("trim_end")')
        app("type", text="0:01")
        app("start")
        st = app("state")
        check(st["items"][0]["state"] == "Ready" and "after the start" in (st["toast"] or ""), "an end before the start: said, nothing starts: %s" % st["toast"])
        app.shot("43-end-before-start")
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


def children(pid):
    """The programs started by `pid` that still run."""
    said = subprocess.run(["powershell", "-NoProfile", "-Command", "@(Get-CimInstance Win32_Process -Filter 'ParentProcessId=%d').Name" % pid],
                          capture_output=True, text=True, creationflags=LOW).stdout.split()
    return [n for n in said if n.startswith("ff")]


def preview(root):
    """Trim: the pictures of the film, its two handles, and nothing left behind."""
    d = os.path.join(root, "films")
    film, tall, sound, broken = (os.path.join(d, n) for n in ("red then blue.mp4", "phone.mp4", "song.mp3", "broken.mp4"))
    x264 = ("-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-g", "25")
    make(film, "-f", "lavfi", "-i", "color=red:s=640x360:r=25:d=4", "-f", "lavfi", "-i", "color=blue:s=640x360:r=25:d=4",
         "-filter_complex", "[0][1]concat=n=2", *x264)
    make(tall, "-f", "lavfi", "-i", "testsrc2=s=1080x1920:r=30:d=20", *x264)
    make(sound, "-f", "lavfi", "-i", "sine=d=3")
    open(broken, "wb").write(b"nothing of a film" * 100)
    name = lambda bgr: None if bgr is None else "red" if bgr[2] > 200 and bgr[0] < 60 else "blue" if bgr[0] > 200 and bgr[2] < 60 else str(bgr)
    seen = lambda s: [name(p) for p in s["preview"]["sides"]]
    quiet = lambda s: s["preview"] and s["preview"]["long"] and not s["preview"]["reading"] and None not in s["preview"]["sides"]
    app = Convert(root, theme="dark")
    try:
        app("set", key="out_dir", value=os.path.join(root, "cut"))
        app("set", key="hw", value=False)
        app("add", paths=[film])
        check(app("state")["preview"] is None, "another preset reads nothing")
        app("opt", key="trim_start", value=0.0)
        app("opt", key="trim_end", value=0.0)
        app("preset", name="trim")
        app.shot("50-trim-reading")
        begun = time.time()
        st = app.wait(lambda s: quiet(s) and None not in s["preview"]["line"], 30, "the pictures")
        print("       all the pictures after %.1f s" % (time.time() - begun))
        check([name(p) for p in st["preview"]["line"]] == ["red"] * 4 + ["blue"] * 4 and seen(st) == ["red", "blue"], "the line and the two pictures")
        app.shot("51-trim")
        row = [h for h in app("hits") if h["id"] == "Cut"][0]["rect"]
        y, (left, width) = row[1] + row[3] / 2, st["preview"]["at"]
        x = lambda secs: left + width * secs / 8

        def drag(a, b, steps=12):
            app("mouse", do="move", x=a, y=y)
            app("mouse", do="down", x=a, y=y)
            slow = 0
            for n in range(1, steps + 1):
                t = time.time()
                app("mouse", do="move", x=a + (b - a) * n / steps, y=y)
                slow = max(slow, time.time() - t)
            app("mouse", do="up", x=b, y=y)
            return slow

        slow = drag(x(8) + 5, x(3) + 5, 60)  # held by its middle, 5 to the right of the time
        st = app.wait(lambda s: quiet(s) and s["preview"]["of"][1] == 2960, 20, "the end")
        check(st["trim_text"] == ["0:00", "0:03"] and seen(st) == ["red", "red"], "the end is dragged to %s, its picture follows" % st["trim_text"][1])
        check(slow < 0.15, "60 moves never hold the window (%.0f ms at most)" % (slow * 1000))
        drag(x(0) - 5, x(1.5) - 5)
        st = app.wait(lambda s: quiet(s) and s["preview"]["of"][0] == 1500, 20, "the start")
        check(st["trim_text"] == ["0:01.5", "0:03"], "the start is dragged: %s" % st["trim_text"])
        app.shot("52-trim-dragged")
        drag(x(1.5) - 5, x(7))
        st = app("state")
        check(st["trim_text"] == ["0:02.9", "0:03"], "the start never passes the end: %s" % st["trim_text"])
        drag(x(2.9) - 5, x(1.5) - 5)
        # typed: the handles and the pictures follow
        app("click", id='Field("trim_end")')
        app("type", text="0:06")
        st = app.wait(lambda s: quiet(s) and s["preview"]["of"][1] == 5960, 20, "typed")
        check(seen(st) == ["red", "blue"], "a time typed moves the picture")
        app("mouse", do="down", x=x(5), y=y)
        st = app("state")
        check(st["trim_text"][1] == "0:05" and st["edit_for"] is None and st["preview"]["held"] is True, "a press between them brings the nearest: %s" % st["trim_text"])
        app("mouse", do="up", x=x(5), y=y)
        app("mouse", do="move", x=x(2), y=y)
        check(app("state")["trim_text"][1] == "0:05", "let go, it stays")
        # the way of each handle, for the keyboard
        way = {h["id"]: h["rect"] for h in app("hits") if h["id"].startswith("Slide")}
        app("click", id="Slide(true)")
        check(app("state")["trim_text"][1] == "0:04" and len(way) == 2, "each handle has its way: %s" % app("state")["trim_text"])
        app("start")
        st = app.wait(lambda s: s["items"][0]["state"] in ("Done", "Failed"), 60, "cut")
        out = st["items"][0]["out"]
        probe = subprocess.run([os.path.join(TOOLS, "ffprobe.exe"), "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", out], capture_output=True, text=True, creationflags=LOW)
        check(abs(float(probe.stdout) - 2.5) < 0.1, "what is made lasts what was kept: %s s" % probe.stdout.strip())
        check(app("state")["preview"]["film"] == film, "the film stays in sight once it is cut")
        # the end put back at the right edge is "The end"
        drag(x(4) + 5, x(8) + 40)
        check(app("state")["trim_text"][1] == "", "at the right edge: the end of the film")
        # several films, a tall one first: named
        app("clear")
        app("add", paths=[tall, film])
        st = app.wait(lambda s: quiet(s) and s["preview"]["film"] == tall and None not in s["preview"]["line"], 30, "the tall one")
        app.shot("53-trim-several")
        # nothing to show: a file that is no film, a song
        for f in (broken, sound):
            for i in app("state")["items"]:
                app("remove", id=i["id"])
            app("add", paths=[f])
            app("preset", name="trim")
            time.sleep(1.5)
            p = app("state")["preview"]
            check(p is None or p["nothing"], "%s: the times alone" % os.path.basename(f))
            app.shot("54-trim-" + os.path.basename(f))
        app("add", paths=[tall])
        app("remove", id=app("state")["items"][0]["id"])
        app("preset", name="mute")
        time.sleep(0.5)
        check(app("state")["preview"] is None and not children(app.proc.pid), "another preset: all is let go")
    finally:
        app.kill()
    # before FFmpeg is there, in French and in the light
    empty = os.path.join(root, "none yet")
    os.makedirs(empty)
    app = Convert(root, lang="fr", theme="light", PLUME_TOOLS_DIR=empty)
    try:
        app("add", paths=[film])
        app("preset", name="trim")
        time.sleep(0.5)
        check(app("state")["preview"] is None and any(h["id"] == 'Action("install")' for h in app("hits")), "without FFmpeg: said, with a button to fetch it")
        app.shot("55-trim-without-ffmpeg")
    finally:
        app.kill()
    app = Convert(root, lang="fr", theme="light")
    try:
        app("add", paths=[tall])
        app("preset", name="trim")
        app.wait(lambda s: quiet(s) and None not in s["preview"]["line"], 30, "in the light")
        app.shot("56-trim-light")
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
    # (a photo no Windows reads: what happens to an iPhone's one without the codec)
    heic = os.path.join(root, "IMG_0001.HEIC")
    open(heic, "wb").write(b"no codec for this")
    for p in photos:
        make(p, "-f", "lavfi", "-i", "color=c=red:s=320x200", "-frames:v", "1")
    film = os.path.join(root, "a film.mp4")
    make(film, "-f", "lavfi", "-i", "testsrc2=s=320x240:r=25:d=2", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p")
    empty = os.path.join(root, "no tools")
    os.makedirs(empty)
    app = Convert(root, PLUME_TOOLS_DIR=empty, PLUME_TEST_FFMPEG_URL="http://127.0.0.1:%d/f.zip" % server.server_port, PLUME_TEST_FFMPEG_SHA256="0" * 64)
    try:
        app("set", key="out_dir", value=None)
        app("add", paths=[film])
        app("preset", name="phone")
        app("start")
        app("add", paths=[heic] + photos)
        app("preset", name="images")
        app("opt", key="img_fmt", value="jpeg")
        app("start")
        st = app.wait(lambda s: [i["state"] for i in s["items"][1:]] == ["Waiting", "Done", "Done"], 30, "the photos, made meanwhile")
        check("start %d Images" % st["items"][1]["id"] in st["log"], "a photo Windows cannot read was tried, and waits for FFmpeg")
        check(st["items"][0]["state"] == "Waiting" and st["tools"].startswith("Installing"), "the film waits for FFmpeg, the photos are made: %s" % st["tools"])
        app.shot("45-waiting-for-ffmpeg")
        go.set()
        st = app.wait(lambda s: s["tools"].startswith("Failed"), 30, "the download is refused")
        check([i["state"] for i in st["items"]] == ["Failed", "Failed", "Done", "Done"], "only the film and that photo fail: %s" % st["items"][1]["error"])
        time.sleep(1)
        check(app("state")["tools"].startswith("Failed"), "and it is not fetched again by itself")
    finally:
        go.set()
        app.kill()
        server.shutdown()


def afternoon(root):
    """A long use of one window: many kinds of files, every preset, cancels, retries, a second round, the dates kept."""
    src, out = os.path.join(root, "stuff"), os.path.join(root, "made")
    os.makedirs(out)
    lav = lambda size, secs: ("-f", "lavfi", "-i", "testsrc2=s=%s:r=25:d=%d" % (size, secs), "-f", "lavfi", "-i", "sine=d=%d" % secs)
    x264 = ("-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p")
    phone, dvd, odd = (os.path.join(src, n) for n in ("IMG 1.mov", "movie.mpg", "été à 100% \u732b.webm"))
    make(phone, *lav("1080x1920", 3), *x264, "-c:a", "aac")
    make(dvd, *lav("720x576", 3), "-vf", "setsar=64/45", "-c:v", "mpeg2video", "-q:v", "3", "-c:a", "ac3")
    make(odd, *lav("321x241", 3), "-c:v", "libvpx", "-c:a", "libopus")
    song = os.path.join(src, "song.flac")
    make(song, "-f", "lavfi", "-i", "sine=d=4")
    photos = [os.path.join(src, "p%d.png" % n) for n in range(1, 13)]
    for n, p in enumerate(photos):
        make(p, "-f", "lavfi", "-i", "testsrc2=s=%dx300" % (200 + 10 * n), "-frames:v", "1")
    broken = os.path.join(src, "broken.mp4")
    open(broken, "wb").write(b"nothing of a film" * 100)
    for p in [phone, dvd, odd, song, broken] + photos:
        os.utime(p, (1500000000, 1500000000))
    before = {p: open(p, "rb").read() for p in [phone, dvd, odd, song, broken] + photos}
    films, over = [phone, dvd, odd], lambda s: s["running"] is None and all(i["state"] in ("Done", "Failed", "Cancelled", "Ready") for i in s["items"])
    app = Convert(root)
    try:
        app("set", key="out_dir", value=out)
        app("set", key="hw", value=False)
        app("set", key="keep_date", value=True)
        made = 0
        for preset, files_, opts in [("phone", films, {}), ("discord", films, {"discord_mb": 10}), ("smaller", films, {}), ("audio", films + [song], {"audio_fmt": "m4a"}),
                                     ("gif", films, {}), ("trim", films, {"trim_start": 1.0, "trim_end": 2.0}), ("mute", films, {}), ("rotate", films, {"rotate": 270}),
                                     ("custom", films, {"container": "webm", "vcodec": "vp9", "acodec": "opus", "sample_rate": 44100, "height": 360}),
                                     ("images", photos, {"img_fmt": "webp"}), ("images", photos, {"img_fmt": "ico"}), ("gif", photos, {"gif_secs": 0.5})]:
            for k, v in opts.items():
                app("opt", key=k, value=v)
            app("add", paths=files_)
            app("preset", name=preset)
            app("start")
            st = app.wait(over, 240, preset)
            new = [i for i in st["items"] if i["preset"] == preset and i["state"] != "Ready"]
            bad = [(os.path.basename(i["src"]), i["error"] or i["state"]) for i in st["items"] if i["state"] != "Done"]
            check(not bad, "%s: %d made %s" % (preset, len(new), bad or ""))
            if preset == "audio":
                app.shot("46-long-list")
            made += len(st["items"])
            app("clear")
        got = files(out)
        check(len(got) == made and len(got) == 27 + 1 + 24 + 1, "every result is there: %d files" % len(got))
        check(all(abs(os.path.getmtime(os.path.join(out, f)) - 1500000000) < 2 for f in got), "with the dates of the originals")
        # a broken file among the others stops nothing; cancelled ones can be tried again
        app("add", paths=[broken, phone, dvd, odd])
        app("preset", name="phone")
        app("start")
        ids = [i["id"] for i in app("state")["items"]]
        app("cancel", id=ids[3])
        st = app.wait(over, 120, "a broken file")
        check([i["state"] for i in st["items"]] == ["Failed", "Done", "Done", "Cancelled"] and "damaged" in st["items"][0]["error"], "a broken file stops nothing: %s" % st["items"][0]["error"])
        app.shot("47-failed-and-cancelled")
        app("retry", id=ids[3])
        st = app.wait(over, 60, "again")
        check(st["items"][3]["state"] == "Done", "tried again, it is made")
        check(len(files(out)) == made + 3 and all(open(p, "rb").read() == b for p, b in before.items()), "nothing half made, and the originals are untouched")
        app("go", view="settings")
        time.sleep(1.5)
        app.shot("48-settings")
        app("click", id='Toggle("keep_date")')
        check(app("state")["settings"]["keep_date"] is False, "the switch of the dates is on the settings page")
    finally:
        app.kill()


if __name__ == "__main__":
    root = tempfile.mkdtemp(prefix="plume-convert-window-")
    try:
        only = sys.argv[sys.argv.index("--only") + 1].split(",") if "--only" in sys.argv else None
        for part in [p for p in (folders, closing, times, preview, without_ffmpeg, afternoon) if not only or p.__name__ in only]:
            part(root)
    finally:
        shutil.rmtree(root, ignore_errors=True)
    print("\n%d ok, %d failed" % (ok, fail))
    sys.exit(1 if fail else 0)
