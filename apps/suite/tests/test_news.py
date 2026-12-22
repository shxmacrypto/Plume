"""End-to-end test of the what's new screen, the Windows start-up entry and the Broken pill.

    python apps/suite/tests/test_news.py <plume-suite.exe built with --features test-hook> [only this section]

Everything is fake: a local server plays GitHub and raw.githubusercontent.com (PLUME_UPDATE_FEED), the data folder is a
throwaway LOCALAPPDATA, the start-up entry goes under HKCU\\Software\\PlumeSuiteTest (PLUME_SUITE_TEST_KEY), never Windows'
Run key. Windows open without activation; pictures of them are taken with PrintWindow.
"""
import ctypes
import ctypes.wintypes as wt
import hashlib
import http.server
import json
import os
import shutil
import socket
import struct
import subprocess
import sys
import threading
import time
import winreg
import zlib

sys.stdout.reconfigure(encoding="utf-8")
HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", "..", ".."))
SUITE = os.path.abspath(sys.argv[1])
ONLY = sys.argv[2] if len(sys.argv) > 2 else ""
WORK = os.path.join(os.environ["TEMP"], "plume-suite-news-test")
SHOTS = os.path.join(ROOT, "target", "shots-1.3-suite")
SAMPLE = os.path.join(ROOT, "docs", "whatsnew", "1.3.0")
PORT_UI, PORT_FEED = 47866, 47867
NEWV = "9.9.9"
GUARD = os.environ.get("PLUME_TEST_GUARD", "")
fails, passed = [], []
u32, k32, psapi = ctypes.windll.user32, ctypes.windll.kernel32, ctypes.windll.psapi
u32.GetForegroundWindow.restype = wt.HWND
u32.GetWindow.restype = wt.HWND
u32.GetWindow.argtypes = [wt.HWND, wt.UINT]


def check(label, ok, extra=""):
    print(("PASS " if ok else "FAIL ") + label + ("" if ok else "   " + str(extra)[:900]), flush=True)
    (passed if ok else fails).append(label)


# ── the fake GitHub
def png(w, h, rgb=(200, 30, 60)):
    def chunk(t, d):
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    raw = (b"\0" + bytes(rgb) * w) * h
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw, 1)) + chunk(b"IEND", b"")


def bomb(w, h):
    b = png(64, 64)
    return b[:16] + struct.pack(">II", w, h) + b[24:]


class Feed(http.server.BaseHTTPRequestHandler):
    tag, files, notes, log, installer, bad_sha, slow = "v" + NEWV, {}, None, [], b"", False, 0
    # the folders of docs/whatsnew (None: the API answers 404), and the files of other versions than the shown one
    listing, others = None, {}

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
        C = Feed
        C.log.append(self.path)
        base = "http://127.0.0.1:%d" % PORT_FEED
        if self.path == "/releases/latest":
            return self.reply(b"", 302, [("Location", base + "/releases/tag/" + C.tag)])
        if self.path == "/latest.json":
            sha = "0" * 64 if C.bad_sha else hashlib.sha256(C.installer).hexdigest()
            return self.reply(json.dumps({"tag_name": C.tag, "html_url": base + "/rel", "assets": [
                {"name": "PlumeSetup.exe", "browser_download_url": base + "/PlumeSetup.exe", "size": len(C.installer), "digest": "sha256:" + sha}]}).encode())
        if self.path == "/PlumeSetup.exe":
            if not C.slow:
                return self.reply(C.installer)
            self.send_response(200)
            self.send_header("Content-Length", str(len(C.installer)))
            self.end_headers()
            for k in range(0, len(C.installer), len(C.installer) // 40 + 1):
                self.wfile.write(C.installer[k:k + len(C.installer) // 40 + 1])
                time.sleep(C.slow / 40)
            return
        if self.path.startswith("/releases/tags/"):
            if C.notes is None:
                return self.reply(b"{}", 404)
            return self.reply(json.dumps({"tag_name": C.tag, "body": C.notes}).encode())
        if self.path.startswith("/contents/docs/whatsnew?ref=v"):
            if C.listing is None:
                return self.reply(b'{"message":"Not Found"}', 404)
            return self.reply(json.dumps([{"name": n, "type": "file" if n.endswith(".md") else "dir"} for n in C.listing]).encode())
        if self.path.startswith("/raw/shxmacrypto/Plume/v"):
            folder, name = self.path.rsplit("/", 2)[1:]
            if folder in C.others:
                f = C.others[folder].get(name)
            else:
                f = None if C.others and folder != C.tag[1:] else C.files.get(name)
            if f is None:
                return self.reply(b"404: Not Found", 404)
            if f == "hang":
                time.sleep(25)
                return
            if f == "redirect":
                return self.reply(b"", 302, [("Location", base + "/elsewhere.png")])
            return self.reply(f)
        self.reply(b"no", 404)


server = http.server.ThreadingHTTPServer(("127.0.0.1", PORT_FEED), Feed)
server.daemon_threads = True
threading.Thread(target=server.serve_forever, daemon=True).start()


def sample(version=NEWV):
    """The published sample of docs/whatsnew/1.3.0, as that version's."""
    files = {n: open(os.path.join(SAMPLE, n), "rb").read() for n in os.listdir(SAMPLE)}
    doc = json.loads(files["whatsnew.json"])
    doc["version"] = version
    files["whatsnew.json"] = json.dumps(doc).encode()
    return files


def manifest(items, version=NEWV, **more):
    return json.dumps(dict({"schema": 1, "version": version, "items": items}, **more)).encode()


def feed(files=None, notes=None, tag="v" + NEWV, bad_sha=False, slow=0, listing=None, others=None):
    Feed.files, Feed.notes, Feed.tag, Feed.bad_sha, Feed.slow, Feed.log = files or {}, notes, tag, bad_sha, slow, []
    Feed.listing, Feed.others = listing, others or {}


def published(folder, version):
    """The manifest published in docs/whatsnew/<folder>, as that version's (texts only)."""
    doc = json.load(open(os.path.join(ROOT, "docs", "whatsnew", folder, "whatsnew.json"), encoding="utf-8"))
    doc["version"] = version
    return {"whatsnew.json": json.dumps(doc).encode()}


# ── the throwaway profile
shutil.rmtree(WORK, ignore_errors=True)
LOCAL, ROAMING = os.path.join(WORK, "local"), os.path.join(WORK, "roaming")
DATA = os.path.join(LOCAL, "Plume", "Suite")
DIR = os.path.join(LOCAL, "Programs", "Plume")
os.makedirs(ROAMING)
os.makedirs(SHOTS, exist_ok=True)
EXE = os.path.join(WORK, "app", "plume-suite.exe")
os.makedirs(os.path.dirname(EXE))
shutil.copy(SUITE, EXE)
BUSY = os.path.join(WORK, "busy.flag")
ENV = dict(os.environ, LOCALAPPDATA=LOCAL, APPDATA=ROAMING, PLUME_SUITE_LANG="en", PLUME_SUITE_THEME="dark", PLUME_SUITE_TEST_KEY="1",
           PLUME_SUITE_DESKTOP=os.path.join(WORK, "desktop"), PLUME_SUITE_TEST_PORT=str(PORT_UI), PLUME_SUITE_NOACTIVATE="1",
           PLUME_UPDATE_FEED="http://127.0.0.1:%d/latest.json" % PORT_FEED, PLUME_SUITE_FAKE_BUSY=BUSY, PLUME_SUITE_FAKE_METERED="0",
           PLUME_SUITE_STARTUP_DELAY="300", PLUME_SUITE_STARTUP_POLL="300", PLUME_SUITE_STARTUP_LIMIT="6000")
ENV.pop("PLUME_SETUP_SANDBOX", None)
# an installer that does nothing: exits with 0 after a moment
Feed.installer = b""


def state_file(**v):
    """What the person decided so far (None: no file)."""
    os.makedirs(DATA, exist_ok=True)
    f = os.path.join(DATA, "whatsnew.json")
    if os.path.exists(f):
        os.remove(f)
    if v:
        open(f, "w").write(json.dumps(v))


def saved():
    try:
        return json.load(open(os.path.join(DATA, "whatsnew.json")))
    except OSError:
        return {}


def fresh(**v):
    shutil.rmtree(os.path.join(DATA, "whatsnew"), ignore_errors=True)
    state_file(**(v or {"seen": VERSION}))


class Ui:
    def __init__(self, *args, env=None, wait=True):
        self.p = subprocess.Popen([EXE, *args], env=dict(ENV, **(env or {})))
        self.f = None
        if wait:
            self.connect()

    def connect(self, timeout=20):
        end = time.time() + timeout
        while time.time() < end:
            if self.p.poll() is not None:
                raise RuntimeError("exited with %s" % self.p.returncode)
            try:
                self.s = socket.create_connection(("127.0.0.1", PORT_UI), timeout=15)
                self.f = self.s.makefile("rw", encoding="utf-8")
                return self
            except OSError:
                time.sleep(0.1)
        raise RuntimeError("no window")

    def cmd(self, c, **more):
        self.f.write(json.dumps(dict({"cmd": c}, **more)) + "\n")
        self.f.flush()
        return json.loads(self.f.readline())

    def state(self):
        return self.cmd("state")

    def wait(self, pred, what, timeout=20):
        end = time.time() + timeout
        while time.time() < end:
            s = self.state()
            if pred(s):
                return s
            time.sleep(0.1)
        check("waiting for " + what, False, s)
        return s

    def hits(self):
        return [h["id"] for h in self.cmd("hits")]

    def click(self, i):
        r = self.cmd("click", id=i)
        time.sleep(0.15)
        if "error" in r:
            check("click " + i, False, self.hits())

    def shot(self, name):
        time.sleep(0.6)
        capture = os.path.join(ROOT, "apps", "fex", "tests", "ui", "capture.ps1")
        subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", capture, "-ProcId", str(self.p.pid), "-Out",
                        os.path.join(SHOTS, name)], capture_output=True)

    def close(self):
        try:
            self.p.terminate()
            self.p.wait(10)
        except OSError:
            pass


def startup(env=None, timeout=20):
    """A --startup run that must end by itself: its exit code, or None if a window opened (then closed)."""
    ui = Ui("--startup", env=env, wait=False)
    try:
        return ui.p.wait(timeout)
    except subprocess.TimeoutExpired:
        return None
    finally:
        if ui.p.poll() is None:
            ui.close()


def reg(name, key=r"Software\PlumeSuiteTest\Run"):
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key) as k:
            return winreg.QueryValueEx(k, name)[0]
    except OSError:
        return None


def clean_reg():
    for k in (r"Software\PlumeSuiteTest", r"Software\Microsoft\Windows\CurrentVersion\Uninstall\PlumeSuiteTest"):
        subprocess.run(["reg", "delete", "HKCU\\" + k, "/f"], capture_output=True)


def section(name):
    run = not ONLY or ONLY == name
    if run:
        print("── " + name, flush=True)
        # never while a game runs (a script that exits with 1 says so)
        while GUARD and subprocess.run(["powershell", "-ExecutionPolicy", "Bypass", "-File", GUARD], capture_output=True).returncode == 1:
            print("   waiting: a game is running", flush=True)
            time.sleep(60)
    return run


REAL_RUN = reg("Plume Suite", r"Software\Microsoft\Windows\CurrentVersion\Run")
clean_reg()
feed(tag="v0.0.1")
state_file()
ui = Ui()
VERSION = ui.state()["version"]
s = ui.wait(lambda s: s["update"]["kind"] == "up-to-date", "up to date")
check("a first run opens no screen and remembers its version", s["screen"] is None and saved().get("seen") == VERSION, (s["screen"], saved()))
ui.close()

try:
    if section("list"):
        # ── the Broken pill and Plume Mail
        os.makedirs(DIR)
        fresh()
        feed(tag="v0.0.1")
        ui = Ui()
        ui.wait(lambda s: s["update"]["kind"] == "up-to-date", "up to date")
        s = ui.state()
        check("Plume Viewer, and only it, is marked broken", [i for i, b in enumerate(s["broken"]) if b] == [3], s["broken"])
        check("Plume Mail can be installed", "Install(2)" in ui.hits(), ui.hits())
        ui.shot("list-broken-not-installed-dark-en.png")
        for e in ("plume-viewer.exe", "plume-mail.exe", "plume.exe", "plume-fex.exe"):
            open(os.path.join(DIR, e), "wb").write(b"x")
        ui.cmd("refresh")
        time.sleep(0.3)
        h = ui.hits()
        ui.cmd("card", app=3)  # (its menu)
        time.sleep(0.3)
        check("installed and broken: it still opens and can be removed", "Open(3)" in h and "Remove(3)" in ui.hits(), (h, ui.hits()))
        ui.shot("list-broken-menu-dark-en.png")
        ui.cmd("key", vk=0x1B)
        time.sleep(0.3)
        ui.shot("list-broken-installed-dark-en.png")
        ui.cmd("reveal", app=11)
        time.sleep(0.3)
        ui.cmd("wheel", dy=-50)
        time.sleep(0.3)
        ui.shot("list-end-dark-en.png")
        ui.close()
        ui = Ui(env={"PLUME_SUITE_LANG": "fr", "PLUME_SUITE_THEME": "light"})
        ui.wait(lambda s: s["update"]["kind"] == "up-to-date", "up to date")
        ui.shot("list-broken-light-fr.png")
        ui.cmd("wheel", dy=-50)
        ui.shot("list-end-light-fr.png")
        ui.close()
        shutil.rmtree(DIR)

    if section("screen"):
        # ── a new version: the screen, with its pictures
        fresh()
        feed(sample())
        ui = Ui(env={"PLUME_SUITE_NEWS_MS": "100000"})
        s = ui.wait(lambda s: s["news"] and s["news"]["done"], "the news")
        check("a new version opens the screen", s["screen"] and s["screen"]["version"] == NEWV and s["screen"]["new"], s["screen"])
        check("six new things, each with its picture", s["news"]["pictures"] == [[1600, 900]] * 6, s["news"])
        check("the apps concerned", s["news"]["apps"] == ["music", "web", "mail", "fex"], s["news"])
        asked = [p for p in Feed.log if p.startswith("/raw/")]
        check("only the manifest and the dark pictures were asked for", len(asked) == 7 and all("/v9.9.9/docs/whatsnew/9.9.9/" in p for p in asked)
              and all(p.endswith(("whatsnew.json", "-dark.jpg")) for p in asked), asked)
        check("the notes were not needed", not any("/releases/tags" in p for p in Feed.log))
        ui.shot("new-dark-en.png")
        h = ui.hits()
        check("Update, Later, Skip, arrows, dots, switch and full notes are there",
              all(x in h for x in ("Update", "Later", "Skip", "Prev", "Next", "Dot(5)", "Startup", "FullNotes", "Back")), h)
        ui.click("Next")
        check("the arrow goes to the next one", ui.state()["screen"]["index"] == 1)
        check("touching it stops the automatic advance", ui.state()["screen"]["auto"] is False)
        ui.click("Prev")
        ui.click("Prev")
        check("the arrow wraps to the last one", ui.state()["screen"]["index"] == 5)
        ui.click("Dot(3)")
        check("a dot goes to its picture", ui.state()["screen"]["index"] == 3)
        ui.shot("new-slide4-dark-en.png")
        check("the right arrow key", ui.cmd("key", vk=0x27)["screen"]["index"] == 4)
        check("the left arrow key", ui.cmd("key", vk=0x25)["screen"]["index"] == 3)
        check("Home and End", ui.cmd("key", vk=0x24)["screen"]["index"] == 0 and ui.cmd("key", vk=0x23)["screen"]["index"] == 5)
        check("the wheel goes forward one picture at a time", ui.cmd("wheel", dy=-1)["screen"]["index"] == 0 and ui.cmd("wheel", dy=-1)["screen"]["index"] == 0)
        time.sleep(0.5)
        check("a sideways swipe of the touchpad too", ui.cmd("wheel", dx=1)["screen"]["index"] == 1)
        check("dragging the picture left goes to the next", ui.cmd("drag", dx=-250)["screen"]["index"] == 2)
        check("dragging it right goes back", ui.cmd("drag", dx=250)["screen"]["index"] == 1)
        check("a tiny drag does nothing", ui.cmd("drag", dx=-20)["screen"]["index"] == 1)
        ui.cmd("drag", dx=-260, hold=True)
        ui.shot("new-dragging-dark-en.png")
        ui.cmd("drag", dx=0)
        ui.cmd("key", vk=0x24)
        ui.click("FullNotes")
        check("the full notes are this version's notes on the site", ui.state()["settings_link"] == "https://plumeweb.netlify.app/notes#v9.9.9", ui.state()["settings_link"])
        ui.close()
        # narrow and short
        fresh()
        ui = Ui(env={"PLUME_SUITE_LANG": "fr", "PLUME_SUITE_THEME": "light", "PLUME_SUITE_NEWS_MS": "100000"})
        s = ui.wait(lambda s: s["screen"] and s["news"]["done"], "the news")
        check("the light pictures for a light theme", all(p.endswith(("whatsnew.json", "-light.jpg")) for p in Feed.log[-7:] if "raw" in p), Feed.log)
        ui.shot("new-light-fr.png")
        ui.cmd("resize", w=576, h=569)
        ui.shot("new-narrow-light-fr.png")
        ui.cmd("resize", w=1500, h=900)
        ui.shot("new-wide-light-fr.png")
        ui.close()
        # the pictures are kept: no second download
        feed(sample())
        ui = Ui(env={"PLUME_SUITE_THEME": "light"})
        ui.wait(lambda s: s["screen"] and s["news"]["done"], "the news")
        check("a second opening downloads nothing again", not any("/raw/" in p for p in Feed.log), Feed.log)
        ui.close()
        os.makedirs(os.path.join(DATA, "whatsnew", "1.0.0"))
        feed(sample("9.9.10"), tag="v9.9.10")
        ui = Ui()
        ui.wait(lambda s: s["news"] and s["news"]["done"] and s["news"]["version"] == "9.9.10", "the next news")
        check("the pictures of old versions are cleaned", os.listdir(os.path.join(DATA, "whatsnew")) == ["9.9.10"], os.listdir(os.path.join(DATA, "whatsnew")))
        ui.close()

    if section("motion"):
        fresh()
        feed(sample())
        ui = Ui(env={"PLUME_SUITE_NEWS_MS": "700"})
        ui.wait(lambda s: s["screen"], "the screen")

        def away(pred, what, timeout=20):
            # the real mouse may be over the window, which holds the pictures still: send it away each time
            return ui.wait(lambda s: pred(ui.cmd("hover")), what, timeout)

        end = time.time() + 2.5
        while time.time() < end:
            ui.cmd("hover", id="Slide")
            time.sleep(0.1)
        check("the mouse resting on the picture holds it", ui.state()["screen"]["index"] == 0 and ui.state()["screen"]["auto"])
        s = away(lambda s: s["screen"]["index"] == 2, "the advance")
        check("the pictures advance by themselves", s["screen"]["auto"], s["screen"])
        away(lambda s: not s["screen"]["auto"], "the end of the advance", timeout=25)
        a = ui.state()["screen"]["index"]
        time.sleep(1.6)
        check("after two rounds nothing moves any more", ui.state()["screen"]["index"] == a)
        ui.close()
        fresh()
        ui = Ui(env={"PLUME_SUITE_NEWS_MS": "300", "PLUME_SUITE_REDUCED_MOTION": "1"})
        ui.wait(lambda s: s["screen"], "the screen")
        time.sleep(1.5)
        s = ui.state()["screen"]
        check("reduce motion: no automatic advance", s["index"] == 0 and not s["auto"], s)
        ui.click("Next")
        check("reduce motion: the arrows still work", ui.state()["screen"]["index"] == 1)
        ui.close()

    if section("answers"):
        fresh()
        feed(sample())
        ui = Ui()
        ui.wait(lambda s: s["screen"], "the screen")
        ui.click("Later")
        s = ui.state()
        check("Later: back to the apps, the strip stays", s["screen"] is None and s["update"]["kind"] == "available" and "Update" in ui.hits(), s)
        check("Later is remembered", saved()["later"]["version"] == NEWV, saved())
        ui.shot("strip-dark-en.png")
        ui.click("WhatsNew")
        check("What's new on the strip opens it again", (ui.state()["screen"] or {}).get("version") == NEWV)
        check("Escape goes back to the apps", ui.cmd("key", vk=0x1B)["screen"] is None)
        ui.close()
        ui = Ui()
        ui.wait(lambda s: s["update"]["kind"] == "available", "the version")
        time.sleep(1)
        check("the same day, the window opens on the apps", ui.state()["screen"] is None)
        ui.close()
        d = saved()
        d["later"]["at"] -= 30 * 3600
        state_file(**d)
        ui = Ui()
        ui.wait(lambda s: s["screen"], "the screen, the next day")
        check("the next day it asks again", True)
        ui.click("Skip")
        check("Skip is remembered", saved()["skipped"] == NEWV and ui.state()["screen"] is None, saved())
        ui.close()
        ui = Ui()
        ui.wait(lambda s: s["update"]["kind"] == "available", "the version")
        time.sleep(1)
        check("a skipped version does not open the screen; the strip can still install it", ui.state()["screen"] is None and "Update" in ui.hits())
        ui.close()
        feed(sample("9.9.10"), tag="v9.9.10")
        ui = Ui()
        ui.wait(lambda s: s["screen"], "the next version")
        check("the version after a skipped one is offered", ui.state()["screen"]["version"] == "9.9.10")
        ui.close()

    if section("fallback"):
        NOTES = "Plume Suite 9.9.9 brings **Jam** to Plume Music.\n\n### Plume Music\n- **Jam**: listen together\n- **Visualizers** that follow the sound\n" \
            "\n### Plume FEx\n- Newest files first\n" + "\n".join("- Line %d of the notes, long enough to see how the text wraps inside its card" % i for i in range(40))
        fresh()
        feed(None, NOTES)
        ui = Ui()
        s = ui.wait(lambda s: s["screen"] and s["news"]["done"], "the notes")
        check("no manifest: the text of the release notes", s["news"]["notes"].startswith("Plume Suite 9.9.9 brings Jam") and "• Jam: listen together" in s["news"]["notes"]
              and s["news"]["items"] == [], s["news"])
        ui.shot("notes-dark-en.png")
        check("the notes scroll", ui.cmd("wheel", dy=-3)["screen"]["notes_scroll"] > 0)
        check("without a manifest the update is still one click", "Update" in ui.hits())
        ui.close()
        ui = Ui(env={"PLUME_SUITE_LANG": "fr", "PLUME_SUITE_THEME": "light"})
        ui.wait(lambda s: s["screen"] and s["news"]["done"], "the notes")
        ui.shot("notes-light-fr.png")
        ui.close()
        fresh()
        feed()
        ui = Ui()
        s = ui.wait(lambda s: s["screen"] and s["news"]["done"], "nothing at all")
        check("nothing at all (no manifest, no notes): the screen still offers the update", "Update" in ui.hits() and s["news"]["notes"] is None, s)
        ui.shot("nothing-dark-en.png")
        ui.close()
        # a manifest that never answers does not hold the update back
        fresh()
        feed({"whatsnew.json": "hang"})
        ui = Ui()
        s = ui.wait(lambda s: s["update"]["kind"] == "available", "the version", timeout=6)
        check("while the news hang, the strip can already update", s["screen"] is None and "Update" in ui.hits(), s)
        ui.click("WhatsNew")
        ui.shot("loading-dark-en.png")
        check("What's new shows it is loading, with Update there", "Update" in ui.hits())
        t = time.time()
        ui.wait(lambda s: s["news"]["done"], "the end of the wait", timeout=40)
        check("a silent server is given up on", time.time() - t < 40)
        ui.close()

    if section("hostile"):
        one = {"title": "T", "text": "t", "app": "music"}
        cases = {
            "a huge manifest": (manifest([one], pad="x" * 200_000), None),
            "a page instead of JSON": (b"<html><script>alert(1)</script></html>", None),
            "another version's manifest": (manifest([one], version="9.9.8"), None),
            "an unknown schema": (manifest([one], schema=99), None),
            "JSON nested 30 000 deep": (b'{"schema":1,"version":"9.9.9","items":' + b"[" * 30000, None),
            "a manifest that redirects": ("redirect", None),
            "no items": (manifest([]), None),
        }
        for name, (m, _) in cases.items():
            fresh()
            feed({"whatsnew.json": m}, "Plain notes")
            ui = Ui()
            s = ui.wait(lambda s: s["screen"] and s["news"]["done"], name)
            check("refused: %s (the notes are shown)" % name, s["news"]["items"] == [] and s["news"]["notes"] == "Plain notes" and not any("elsewhere" in p for p in Feed.log), s["news"])
            ui.close()
        fresh()
        big = png(64, 64) + b"\0" * (3 << 20)
        files = {
            "bomb.png": bomb(60000, 60000), "gif.png": b"GIF89a" + b"\0" * 400, "html.jpg": b"<html>" * 50, "big.png": big, "away.png": "redirect",
            "truncated.png": png(1600, 900)[:200], "tiny.png": png(2, 2), "good.png": png(320, 180), "exe.png": b"MZ" + b"\x90" * 500,
            "whatsnew.json": manifest([
                {"title": "<script>alert(1)</script>", "text": "\u202egnp.exe' OR 1=1; DROP TABLE x;-- {v} {app} %s", "app": "music", "picture": "bomb.png"},
                {"title": "B" * 5000, "text": "word " * 5000, "app": "../../x", "picture": "gif.png"},
                {"title": "Wrong host", "text": "t", "picture": "https://evil.example/a.png"},
                {"title": "Other folder", "text": "t", "picture": "../../../README.md"},
                {"title": "Not an image", "text": "t", "picture": "html.jpg"},
                {"title": "Too big", "text": "t", "picture": "big.png"},
                {"title": "Redirect", "text": "t", "picture": "away.png"},
                {"title": "Truncated", "text": "t", "picture": "truncated.png"},
                {"title": "Tiny", "text": "t", "picture": "tiny.png"},
                {"title": "A program", "text": "t", "picture": "exe.png"},
                {"title": "Good", "text": "t", "picture": "good.png"},
                {"title": ["x"], "text": 7},
            ] + [{"title": "more"}] * 300, apps=["music"] * 1000 + ["evil", 7, None, "web"]),
        }
        feed(files)
        ui = Ui(env={"PLUME_SUITE_NEWS_MS": "100000"})
        s = ui.wait(lambda s: s["screen"] and s["news"]["done"], "the hostile manifest")
        n = s["news"]
        check("of all the hostile pictures only the good one is kept", [i for i, p in enumerate(n["pictures"]) if p] == [10], n["pictures"])
        check("at most twelve entries, the broken one left out", len(n["items"]) <= 12, len(n["items"]))
        check("text that looks like code is only text, without reversed characters", n["items"][0]["title"][0] == "<script>alert(1)</script>"
              and "\u202e" not in n["items"][0]["text"][0], n["items"][0])
        check("texts are cut", len(n["items"][1]["title"][0]) == 80 and len(n["items"][1]["text"][0]) <= 240)
        check("unknown apps are ignored", n["items"][1]["app"] is None and n["apps"] == ["music"], n["apps"])
        # (and the list of versions with news, at this tag, for what was missed since the installed one; since 2.0.0
        # apps.json of that release too: each app's own version)
        asked = [p for p in Feed.log if not p.startswith(("/releases/latest", "/raw/shxmacrypto/Plume/v9.9.9/docs/whatsnew/9.9.9/"))
                 and p not in ("/contents/docs/whatsnew?ref=v9.9.9", "/releases/download/v9.9.9/apps.json")]
        check("nothing was asked from anywhere else", asked == [], asked)
        kept = sorted(os.listdir(os.path.join(DATA, "whatsnew", NEWV)))
        check("only the manifest and the good picture are on the disk", kept == ["p-good.png", "whatsnew.json"], kept)
        ui.shot("hostile-dark-en.png")
        ui.click("Dot(1)")
        ui.shot("hostile-long-dark-en.png")
        ui.close()
        # tags that are not versions: never in an address
        for tag in ("v9.9.9-beta", "v9.9.9+x", "nightly9"):
            fresh()
            feed(sample(), tag=tag)
            ui = Ui()
            time.sleep(1.5)
            s = ui.state()
            check("the tag %s opens no screen and asks for no file" % tag, s["screen"] is None and not any("/raw/" in p or "/releases/tags" in p for p in Feed.log), (s["screen"], Feed.log))
            ui.close()

    if section("startup"):
        quiet = {"NothingNew": 0, "SwitchedOff": 2, "Metered": 3, "Waited": 4, "AlreadyThere": 5, "NotNow": 6, "Offline": 7, "Stopped": 8}
        fresh()
        feed(tag="v" + VERSION)
        check("--startup, nothing new: no window, exits by itself", startup() == quiet["NothingNew"])
        check("it asked GitHub exactly once, for the version only", Feed.log == ["/releases/latest"], Feed.log)
        feed(sample())
        fresh(seen=VERSION, startup_off=True)
        check("--startup, switched off: no window", startup() == quiet["SwitchedOff"])
        check("and no network at all", Feed.log == [], Feed.log)
        fresh()
        open(os.path.join(DATA, "whatsnew.json"), "w").write("{damaged")
        check("--startup, damaged settings: no window", startup() == quiet["SwitchedOff"])
        fresh(seen=VERSION, skipped=NEWV)
        check("--startup, version skipped: no window", startup() == quiet["NotNow"])
        now = int(time.time() - time.timezone + (3600 if time.localtime().tm_isdst else 0))
        fresh(seen=VERSION, later={"version": NEWV, "at": now - 60})
        check("--startup, put off until tomorrow: no window", startup() == quiet["NotNow"])
        fresh()
        feed(sample())
        check("--startup, metered connection: no window", startup(env={"PLUME_SUITE_FAKE_METERED": "1"}) == quiet["Metered"])
        check("and no network at all on it", Feed.log == [], Feed.log)
        open(BUSY, "w").write("x")
        t = time.time()
        check("--startup, full-screen program in front until the limit: no window", startup() == quiet["Waited"])
        check("it waited politely first, without any network", time.time() - t > 5 and Feed.log == [], (time.time() - t, Feed.log))
        # the full-screen program ends: then the window comes
        ui = Ui("--startup", wait=False, env={"PLUME_SUITE_STARTUP_LIMIT": "60000"})
        time.sleep(3)
        check("still waiting behind the full-screen program", ui.p.poll() is None)
        other = startup()
        check("a second --startup goes away at once", other == quiet["AlreadyThere"], other)
        os.remove(BUSY)
        front = u32.GetForegroundWindow()
        ui.connect()
        s = ui.wait(lambda s: s["screen"], "the start-up window")
        check("once it ends, the window opens, pictures ready", s["from_startup"] and s["news"]["done"] and len([p for p in s["news"]["pictures"] if p]) == 6, s)
        check("it did not take the focus", not s["focused"] and u32.GetForegroundWindow() != s["hwnd"], (s["focused"], front, u32.GetForegroundWindow()))
        # where it stands: below the window in front
        front = u32.GetForegroundWindow()
        order, h = [], u32.GetTopWindow(None)
        while h:
            order.append(h)
            h = u32.GetWindow(h, 2)
        cls = ctypes.create_unicode_buffer(64)
        u32.GetClassNameW(front, cls, 64)
        shell = cls.value in ("Progman", "WorkerW", "Shell_TrayWnd")
        check("it stands behind the window in use (%s)" % cls.value, shell or not front or front not in order or order.index(s["hwnd"]) > order.index(front))
        ui.shot("startup-dark-en.png")
        check("another --startup while it is open goes away", startup() == quiet["AlreadyThere"])
        ui.click("Later")
        try:
            ui.p.wait(10)
        except subprocess.TimeoutExpired:
            pass
        check("Later closes the start-up window", ui.p.poll() is not None)
        check("and asks again tomorrow only", saved()["later"]["version"] == NEWV and startup() == quiet["NotNow"], saved())
        ui.close()
        fresh()
        ui = Ui("--startup")
        ui.wait(lambda s: s["screen"], "the start-up window")
        ui.cmd("close")
        ui.p.wait(10)
        check("closing the start-up window without an answer means later", saved().get("later", {}).get("version") == NEWV, saved())
        fresh()
        ui = Ui("--startup")
        ui.wait(lambda s: s["screen"], "the start-up window")
        ui.click("Skip")
        ui.p.wait(10)
        check("Skip closes it for good", saved()["skipped"] == NEWV and startup() == quiet["NotNow"], saved())
        fresh()
        ui = Ui("--startup", env={"PLUME_SUITE_LANG": "fr", "PLUME_SUITE_THEME": "light"})
        ui.wait(lambda s: s["screen"], "the start-up window")
        ui.shot("startup-light-fr.png")
        ui.click("Back")
        s = ui.state()
        check("My apps turns it into the normal window", s["screen"] is None and not s["from_startup"] and ui.p.poll() is None, s)
        ui.close()
        # no manifest at start-up: notes only
        fresh()
        feed(None, "Only notes")
        ui = Ui("--startup")
        s = ui.wait(lambda s: s["screen"], "the start-up window")
        check("at start-up too, no manifest means the notes", s["news"]["notes"] == "Only notes", s["news"])
        ui.close()
        # no network
        fresh()
        check("--startup without GitHub: no window", startup(env={"PLUME_UPDATE_FEED": "http://127.0.0.1:9/latest.json"}) == quiet["Offline"])
        # an installation stops the waiting one
        open(BUSY, "w").write("x")
        ui = Ui("--startup", wait=False, env={"PLUME_SUITE_STARTUP_LIMIT": "60000"})
        time.sleep(1.5)
        subprocess.run([EXE, "--register"], env=ENV, timeout=60)
        # (the test port gives the event its name: the same for both)
        check("--register stops a waiting --startup", ui.p.wait(10) == quiet["Stopped"])
        os.remove(BUSY)

    if section("update"):
        # an installer that waits a few seconds (longer than a picture takes on a busy PC) and exits with 0
        src = os.path.join(WORK, "ok.rs")
        open(src, "w").write("fn main(){std::thread::sleep(std::time::Duration::from_millis(6000));}")
        ok = os.path.join(WORK, "ok.exe")
        r = subprocess.run(["rustc", "-O", src, "-o", ok], capture_output=True, text=True)
        Feed.installer = open(ok, "rb").read() if os.path.exists(ok) else b""
        check("the pretend installer is built", bool(Feed.installer), r.stderr)
        fresh()
        feed(sample(), slow=4)
        ui = Ui(env={"PLUME_SUITE_NEWS_MS": "100000"})
        ui.wait(lambda s: s["screen"] and s["news"]["done"], "the screen")
        ui.click("Update")
        ui.wait(lambda s: s["update"]["kind"] == "downloading" and s["update"]["percent"] > 30, "the download")
        ui.shot("updating-dark-en.png")
        check("while it downloads, the pictures still turn", ui.cmd("key", vk=0x27)["screen"]["index"] == 1)
        ui.wait(lambda s: s["update"]["kind"] == "installing", "the installation")
        s = ui.wait(lambda s: s["update"]["kind"] in ("done", "failed"), "the end", timeout=30)
        check("Update now downloads, checks and installs", s["update"]["kind"] == "done", s["update"])
        check("then the screen says it is done, and shows what is new again", s["screen"]["version"] == NEWV and not s["screen"]["new"] and "GotIt" in ui.hits(), s["screen"])
        ui.shot("updated-dark-en.png")
        ui.click("GotIt")
        check("Got it goes back to the apps", ui.state()["screen"] is None)
        ui.close()
        fresh()
        feed(sample(), slow=2)
        ui = Ui(env={"PLUME_SUITE_LANG": "fr", "PLUME_SUITE_THEME": "light"})
        ui.wait(lambda s: s["screen"] and s["news"]["done"], "the screen")
        ui.click("Update")
        ui.wait(lambda s: s["update"]["kind"] == "downloading" and s["update"]["percent"] > 30, "the download")
        ui.shot("updating-light-fr.png")
        ui.wait(lambda s: s["update"]["kind"] == "done", "the end", timeout=30)
        ui.shot("updated-light-fr.png")
        ui.close()
        # the fingerprint still decides: a manifest changes nothing
        fresh()
        feed(sample(), bad_sha=True)
        ui = Ui()
        ui.wait(lambda s: s["screen"] and s["news"]["done"], "the screen")
        ui.click("Update")
        s = ui.wait(lambda s: s["update"]["kind"] == "failed", "the refusal")
        check("a wrong SHA-256 is refused, and the screen says so", "SHA-256" in s["update"]["error"] and "Update" in ui.hits() and "Later" in ui.hits(), s["update"])
        ui.shot("failed-dark-en.png")
        feed(sample())
        ui.click("Update")
        s = ui.wait(lambda s: s["update"]["kind"] in ("done",), "the second try", timeout=30)
        check("Try again works", s["update"]["kind"] == "done", s["update"])
        ui.close()
        # --update-now (another app's button): the screen follows, the update does not wait for it
        fresh()
        feed({"whatsnew.json": "hang"})
        t = time.time()
        ui = Ui("--update-now")
        s = ui.wait(lambda s: s["update"]["kind"] in ("done", "failed"), "the update", timeout=30)
        check("--update-now is not delayed by news that hang", s["update"]["kind"] == "done" and time.time() - t < 7, (s["update"], time.time() - t))
        ui.close()

    if section("after"):
        fresh(seen="1.0.0")
        feed(sample(VERSION), tag="v" + VERSION)
        ui = Ui()
        s = ui.wait(lambda s: s["screen"] and s["news"]["done"], "the screen")
        check("after an update: You now have this version, with its pictures", s["screen"]["version"] == VERSION and not s["screen"]["new"]
              and len([p for p in s["news"]["pictures"] if p]) == 6, s)
        check("it is remembered as seen", saved()["seen"] == VERSION, saved())
        ui.shot("after-dark-en.png")
        ui.close()
        ui = Ui()
        ui.wait(lambda s: s["update"]["kind"] == "up-to-date", "up to date")
        time.sleep(1)
        check("the next time it does not come back", ui.state()["screen"] is None)
        ui.click("WhatsNew")
        s = ui.wait(lambda s: s["screen"], "What's new")
        check("What's new in the window shows it again, from the disk", s["screen"]["version"] == VERSION)
        ui.close()
        ui = Ui("--updated", env={"PLUME_SUITE_LANG": "fr", "PLUME_SUITE_THEME": "light"})
        s = ui.wait(lambda s: s["screen"], "the screen")
        check("the window restarted by the update opens on it", s["update"]["kind"] == "done" and s["screen"]["version"] == VERSION, s)
        ui.shot("after-light-fr.png")
        ui.close()
        # at sign-in: once
        fresh(seen="1.0.0")
        ui = Ui("--startup")
        s = ui.wait(lambda s: s["screen"], "the start-up window")
        check("an update made by another app is shown once at sign-in", s["screen"]["version"] == VERSION and s["from_startup"], s)
        ui.click("GotIt")
        ui.p.wait(10)
        check("then never again", startup() == 0)
        # nothing to show for it (no manifest, no notes): not even a window
        fresh(seen="1.0.0")
        feed(tag="v" + VERSION)
        check("an update without any news opens no window at sign-in", startup() == 7)
        # already seen before: a new version goes first
        fresh(seen="1.0.0")
        feed(sample())
        ui = Ui("--startup")
        s = ui.wait(lambda s: s["screen"], "the start-up window")
        check("a newer version goes before the installed one's news", s["screen"]["version"] == NEWV and s["screen"]["new"], s["screen"])
        ui.close()

    if section("missed"):
        # ── versions skipped since the last one seen: their news under the pictures, newest first
        missed_feed = dict(listing=["9.9.8", "9.9.7", "9.9.6", "9.9.5", "9.9.9", "9.9.10", "0.0.1", "README.md"],
                           others={"9.9.8": published("1.3.2", "9.9.8"), "9.9.7": published("1.3.1", "9.9.7"), "9.9.5": published("1.3.0", "9.9.5")})
        fresh()
        feed(sample(), **missed_feed)
        ui = Ui(env={"PLUME_SUITE_NEWS_MS": "100000"})
        s = ui.wait(lambda s: s["news"] and s["news"]["done"], "the news")
        m = s["news"]["missed"]
        check("what was missed: the versions in between that have news, newest first", m and [v["version"] for v in m["versions"]] == ["9.9.8", "9.9.7", "9.9.5"]
              and m["since"] == VERSION and m["more"] == 0, m)
        check("with their titles", m and m["versions"][1]["titles"] == [["Albums stay in place", "Les albums restent en place"]], m)
        check("the pictures are still there", s["news"]["pictures"] == [[1600, 900]] * 6, s["news"]["pictures"])
        asked = [p for p in Feed.log if p.startswith(("/raw/", "/contents/"))]
        check("one list, the missed manifests, never their pictures", len([p for p in asked if p.startswith("/contents/")]) == 1
              and not any(("/9.9.8/" in p or "/9.9.7/" in p or "/9.9.5/" in p) and not p.endswith("whatsnew.json") for p in asked), asked)
        check("the screen opened as usual", s["screen"] and s["screen"]["new"] and s["screen"]["page"] == 0 and s["screen"]["page_room"] > 0, s["screen"])
        check("the heading of the section shows under the pictures", "Missed" in ui.hits(), ui.hits())
        ui.shot("missed-top-dark-en.png")
        s = ui.cmd("wheel", dy=-2)
        check("the wheel scrolls the page, not the pictures", s["screen"]["page"] > 0 and s["screen"]["index"] == 0, s["screen"])
        time.sleep(0.4)
        check("the touchpad sideways still turns them", ui.cmd("wheel", dx=1)["screen"]["index"] == 1)
        check("the right arrow too", ui.cmd("key", vk=0x27)["screen"]["index"] == 2)
        check("Home goes back to the top", ui.cmd("key", vk=0x24)["screen"]["page"] == 0)
        ui.click("Missed")
        s = ui.state()
        check("a click on the heading brings the section up", s["screen"]["page"] > 0, s["screen"])
        ui.shot("missed-section-dark-en.png")
        s = ui.cmd("key", vk=0x23)
        check("End goes to the bottom", s["screen"]["page"] == s["screen"]["page_room"], s["screen"])
        ui.shot("missed-end-dark-en.png")
        check("buttons under the scrolled page are not clickable through it", "Update" in ui.hits() and "Slide" not in ui.hits(), ui.hits())
        ui.close()
        fresh()
        feed(sample(), **missed_feed)
        ui = Ui(env={"PLUME_SUITE_LANG": "fr", "PLUME_SUITE_THEME": "light", "PLUME_SUITE_NEWS_MS": "100000"})
        ui.wait(lambda s: s["news"] and s["news"]["done"] and s["news"]["missed"], "the news")
        ui.shot("missed-top-light-fr.png")
        ui.click("Missed")
        ui.shot("missed-section-light-fr.png")
        ui.cmd("resize", w=576, h=569)
        time.sleep(0.3)
        ui.cmd("key", vk=0x24)
        ui.click("Missed")
        ui.shot("missed-narrow-light-fr.png")
        ui.close()
        # a failed manifest is left out, the others stay; past eight, a line leads to the release notes
        many = ["9.9.%d" % k for k in range(11)] + ["9.8.%d" % k for k in range(3)]
        others = {v: published("1.3.1", v) for v in many}
        others["9.9.7"] = {"whatsnew.json": b"<html>"}
        fresh()
        feed(sample(), listing=many, others=others)
        ui = Ui()
        s = ui.wait(lambda s: s["news"] and s["news"]["done"], "the news")
        m = s["news"]["missed"]
        check("at most eight, the newest; a broken one is left out", m and [v["version"] for v in m["versions"]] == ["9.9.8", "9.9.6", "9.9.5", "9.9.4", "9.9.3", "9.9.2", "9.9.1"]
              and m["more"] == 4, m)
        ui.cmd("key", vk=0x23)
        ui.click("MissedMore")
        check("and N more: the release notes", ui.state()["settings_link"] == "https://plumeweb.netlify.app/notes", ui.state()["settings_link"])
        ui.shot("missed-more-dark-en.png")
        ui.close()
        # no list (offline, API refused): no section, the screen as before
        fresh()
        feed(sample())
        ui = Ui()
        s = ui.wait(lambda s: s["news"] and s["news"]["done"], "the news")
        check("no list: no section", s["news"]["missed"] is None and s["screen"]["page_room"] == 0 and "Missed" not in ui.hits(), s)
        # (the screen does not listen to the wheel during its first 350 ms: a wheel still turning when it opens)
        time.sleep(0.45)
        check("and the wheel turns the pictures again", ui.cmd("wheel", dy=-1)["screen"]["index"] == 1)
        ui.close()
        # one version further: nothing to ask, nothing shown
        major, minor, patch = (VERSION.split(".") + ["0", "0"])[:3]
        nxt = "%s.%s.%d" % (major, minor, int(patch) + 1)
        fresh()
        feed(sample(nxt), tag="v" + nxt, listing=[nxt, VERSION])
        ui = Ui()
        s = ui.wait(lambda s: s["news"] and s["news"]["done"], "the news")
        check("updating by one version: no section, and no list asked for", s["news"]["missed"] is None and not any("/contents/" in p for p in Feed.log), Feed.log)
        ui.close()
        # after an update from an old version: what was missed since it; then never again, even from What's new
        fresh(seen="1.0.0")
        feed(sample(VERSION), tag="v" + VERSION, listing=["1.0.0", "1.0.5", VERSION], others={"1.0.5": published("1.3.1", "1.0.5")})
        ui = Ui()
        s = ui.wait(lambda s: s["screen"] and s["news"]["done"], "the screen")
        m = s["news"]["missed"]
        check("after an update: what was missed since the version before", not s["screen"]["new"] and m and m["since"] == "1.0.0"
              and [v["version"] for v in m["versions"]] == ["1.0.5"], s)
        check("it is remembered as seen", saved()["seen"] == VERSION, saved())
        ui.shot("missed-after-dark-en.png")
        ui.close()
        feed(sample(VERSION), tag="v" + VERSION, listing=["1.0.0", "1.0.5", VERSION], others={"1.0.5": published("1.3.1", "1.0.5")})
        ui = Ui()
        ui.wait(lambda s: s["update"]["kind"] == "up-to-date", "up to date")
        ui.click("WhatsNew")
        s = ui.wait(lambda s: s["screen"] and s["news"]["done"], "What's new")
        check("What's new later: no section, no list asked for", s["news"]["missed"] is None and not any("/contents/" in p for p in Feed.log), Feed.log)
        ui.close()
        # a first installation has nothing missed (and an unknown version before: nothing either)
        state_file()
        feed(sample(VERSION), tag="v" + VERSION, listing=["1.0.5", VERSION], others={"1.0.5": published("1.3.1", "1.0.5")})
        ui = Ui()
        ui.wait(lambda s: s["update"]["kind"] == "up-to-date", "up to date")
        ui.click("WhatsNew")
        s = ui.wait(lambda s: s["screen"] and s["news"]["done"], "What's new")
        check("a first installation: no section", s["news"]["missed"] is None and not any("/contents/" in p for p in Feed.log), Feed.log)
        ui.close()
        # at sign-in, everything is loaded before the window shows
        fresh(seen="1.0.0")
        feed(sample(VERSION), tag="v" + VERSION, listing=["1.0.5", VERSION], others={"1.0.5": published("1.3.1", "1.0.5")})
        ui = Ui("--startup")
        s = ui.wait(lambda s: s["screen"], "the start-up window")
        check("--startup: the section is there from the start", s["news"]["missed"] and s["news"]["missed"]["since"] == "1.0.0", s["news"])
        ui.close()

    if section("entry"):
        clean_reg()
        state_file()
        UN = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\PlumeSuiteTest"
        os.makedirs(DIR, exist_ok=True)

        def register():
            return subprocess.run([EXE, "--register"], env=ENV, timeout=60).returncode

        register()
        want = '"%s" --startup' % os.path.join(DIR, "plume-suite.exe")
        check("--register adds the start-up entry (on by default)", reg("Plume Suite") == want, reg("Plume Suite"))
        check("a first installation has no news to show", saved()["seen"] == VERSION, saved())
        feed(tag="v0.0.1")
        ui = Ui()
        ui.wait(lambda s: s["update"]["kind"] == "up-to-date", "up to date")
        ui.cmd("tab", tab="settings", sub=1)  # the switch of Plume Suite, on Startup and shortcuts
        time.sleep(0.5)
        n = "Page(%d)" % ui.cmd("page")["suite_n"]
        ui.click(n)
        check("the switch removes the entry", reg("Plume Suite") is None and ui.state()["startup_on"] is False)
        register()
        check("an update does not bring it back", reg("Plume Suite") is None and saved()["startup_off"], saved())
        ui.click(n)
        check("the switch brings it back", reg("Plume Suite") == want and ui.state()["startup_on"])
        ui.close()
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Software\PlumeSuiteTest\Run", 0, winreg.KEY_WRITE) as k:
            winreg.DeleteValue(k, "Plume Suite")
        register()
        check("removed by hand (registry, another tool): an update does not bring it back either", reg("Plume Suite") is None and saved()["startup_off"], saved())
        ui = Ui()
        check("and the switch shows it is off", ui.state()["startup_on"] is False)
        ui.cmd("tab", tab="settings", sub=1)
        time.sleep(0.5)
        ui.click(n)
        ui.close()
        os.makedirs(os.path.join(DATA, "whatsnew", "1.0.0"), exist_ok=True)
        subprocess.run([EXE, "--unregister"], env=ENV, timeout=60)
        check("--unregister removes it", reg("Plume Suite") is None and reg("DisplayVersion", UN) is None)
        check("and the kept pictures, not the person's choices", not os.path.exists(os.path.join(DATA, "whatsnew")) and saved().get("seen") == VERSION, saved())
        register()
        check("installing again after an uninstall puts it back (it was on)", reg("Plume Suite") == want, saved())
        state_file()
        with winreg.CreateKey(winreg.HKEY_CURRENT_USER, UN) as k:
            winreg.SetValueEx(k, "DisplayVersion", 0, winreg.REG_SZ, "1.0.0")
        register()
        check("coming from a version without this screen: its news will be shown once", saved()["seen"] == "1.0.0" and reg("DisplayVersion", UN) == VERSION, saved())
        subprocess.run([EXE, "--register"], env=dict(ENV, PLUME_SETUP_SANDBOX="1"), timeout=60)
        subprocess.run([EXE, "--unregister"], env=ENV, timeout=60)

    if section("cost"):
        class PMC(ctypes.Structure):
            _fields_ = [("cb", wt.DWORD), ("faults", wt.DWORD)] + [(n, ctypes.c_size_t) for n in
                        ("peak_ws", "ws", "qpp", "qp", "qpn", "qn", "pagefile", "peak_pagefile", "private")]

        class FT(ctypes.Structure):
            _fields_ = [("lo", wt.DWORD), ("hi", wt.DWORD)]

        def cost(p):
            c = PMC()
            c.cb = ctypes.sizeof(c)
            h = wt.HANDLE(int(p._handle))
            psapi.GetProcessMemoryInfo(h, ctypes.byref(c), c.cb)
            t = [FT() for _ in range(4)]
            k32.GetProcessTimes(h, *[ctypes.byref(x) for x in t])
            cpu = sum((x.hi << 32) + x.lo for x in t[2:]) / 1e4
            return c, cpu

        fresh()
        feed(tag="v" + VERSION)
        for _ in range(3):
            t = time.time()
            p = subprocess.Popen([EXE, "--startup"], env=dict(ENV, PLUME_SUITE_STARTUP_DELAY="0"))
            p.wait(20)
            took = time.time() - t
            c, cpu = cost(p)
            print("   nothing new: %d ms in all, %.0f ms of processor, peak %.1f MB (private %.1f MB)" % (took * 1000, cpu, c.peak_ws / 1e6, c.peak_pagefile / 1e6))
        open(BUSY, "w").write("x")
        p = subprocess.Popen([EXE, "--startup"], env=dict(ENV, PLUME_SUITE_STARTUP_LIMIT="30000", PLUME_SUITE_STARTUP_POLL="1000"))
        time.sleep(3)
        _, a = cost(p)
        time.sleep(20)
        c, b = cost(p)
        print("   waiting behind a full-screen program: %.1f ms of processor in 20 s (20 checks; 1 a minute for real), %.1f MB (private %.1f MB)"
              % (b - a, c.ws / 1e6, c.private / 1e6))
        check("waiting costs almost nothing", b - a < 120, b - a)
        p.terminate()
        os.remove(BUSY)
        fresh()
        feed(sample())
        ui = Ui("--startup")
        ui.wait(lambda s: s["screen"], "the window")
        time.sleep(2)
        c, a = cost(ui.p)
        ui.cmd("key", vk=0x23)
        time.sleep(1)
        _, a = cost(ui.p)
        time.sleep(10)
        c, b = cost(ui.p)
        print("   the window open, not touched any more: %.0f ms of processor in 10 s, %.1f MB (private %.1f MB)" % (b - a, c.ws / 1e6, c.private / 1e6))
        ui.close()
finally:
    server.shutdown()
    clean_reg()

check("Windows' own Run key was not touched", reg("Plume Suite", r"Software\Microsoft\Windows\CurrentVersion\Run") == REAL_RUN)
print("ALL %d PASS" % len(passed) if not fails else "%d passed, FAILED: " % len(passed) + ", ".join(fails))
sys.exit(1 if fails else 0)
