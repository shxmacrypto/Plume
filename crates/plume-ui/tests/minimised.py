"""A minimised window is not drawn, and is drawn again when it comes back, on every page of every app.

  python crates/plume-ui/tests/minimised.py <key>=<program.exe> [<key>=<program.exe> ...]

`key` is the app's (boost, cut, create...), the program a `--features test-hook` build. Run it on a desktop nobody
sees (docs/ai/global/testing.md): it shows windows and minimises them. Each app starts with an empty profile of its
own in a temporary folder. For each page: the window is minimised, asked for images as the app does itself, then put
back. PLUME_PAINT_LOG (test builds) counts the images. Only the programs started here are ended.
"""
import ctypes, json, os, shutil, socket, subprocess, sys, tempfile, time
from ctypes import wintypes as w

u = ctypes.WinDLL("user32")
u.SendMessageTimeoutW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM, w.UINT, w.UINT, ctypes.c_void_p]
LOW = 0x4000 | 0x08000000
MINIMISE, RESTORE = 6, 9

# What opens each page: commands of the app's test socket, one after the other. An app that is not here is tried on its
# first page and on whatever its `hits` answer calls a page.
PAGES = {
    "cut": [[{"cmd": "new"}], [{"cmd": "dialog", "which": "settings"}], [{"cmd": "dialog", "which": "help"}]],
    # (its list of fonts, open over a narrow window, ended the program up to 2.3.1)
    "create": [[{"cmd": "template", "key": "story-sale"}], [{"cmd": "click", "id": "Tool(Text)"}, {"cmd": "click", "id": "Canvas"}, {"cmd": "click", "id": "FontMenu"}]],
    "launcher": [[{"cmd": "settings"}]],
    "mail": [[{"cmd": "page", "page": "settings"}]],
    # (its settings ended it, up to 2.3.1)
    "music": [[{"cmd": "go", "view": p}] for p in ("home", "search", "songs", "albums", "artists", "liked", "downloads", "settings")],
}

class App:
    def __init__(self, key, exe, port):
        self.key, self.dir = key, tempfile.mkdtemp(prefix="plume-min-")
        self.log = os.path.join(self.dir, "paint.log")
        reg, nowhere = rf"Software\PlumeMinimisedTest-{os.getpid()}", "http://127.0.0.1:9"
        env = {k: v for k, v in os.environ.items() if not k.startswith("PLUME_")}
        env.update(PLUME_PAINT_LOG=self.log, PLUME_CRASH_LOG=os.path.join(self.dir, "crash.log"), PLUME_SUITE_LANG="en", PLUME_SUITE_THEME="dark",
                   PLUME_SUITE_GLASS="0", LOCALAPPDATA=os.path.join(self.dir, "local"), APPDATA=os.path.join(self.dir, "roaming"))
        # nothing of the real PC: no registry, clipboard, shortcut, sound, screen, network, file associations or index
        own = {"DIR": os.path.join(self.dir, "data"), "PROFILE": os.path.join(self.dir, "data"), "TEST_PORT": port, "NOACTIVATE": 1,
               "RUN_KEY": reg + r"\Run", "REG_ROOT": reg, "KEYBOARD_KEY": reg + r"\Keyboard", "CLASSES_ROOT": reg + r"\Classes"}
        own.update({
            "boost": {"FAKE": 1},
            "clipboard": {"LISTEN": 0, "HOTKEY": "none", "FAKE_INPUT": os.path.join(self.dir, "input.log")},
            "drop": {"BIND": "127.0.0.1", "PORT": port + 200},
            "fex": {"INDEX_ROOTS": "", "NO_HOOK": 1},
            "launcher": {"HOTKEY": "none", "APPS_DIR": self.dir, "FILE_ROOTS": self.dir, "WINDOWS": "Notes|Notes"},
            "mail": {"TEST_SECURITY": "plain"},
            "music": {k: nowhere for k in ("YTM", "YOUTUBE", "ITUNES", "DEEZER", "LRCLIB", "APPLE", "SPOTIFY", "SPOTIFY_API", "LISTENBRAINZ", "COMMUNITY", "JAM_SERVER", "YTDLP_URL")},
            "passwords": {"FAKE_HELLO": 1, "FAKE_CLIPBOARD": 1, "FAKE_INPUT": os.path.join(self.dir, "input.log")},
            "replay": {"KEYS": "none", "SILENT": 1, "CLIPBOARD": "off", "TRAY": "off", "WATCH": "off", "FAKE_AUDIO": 1},
            "snap": {"HOTKEYS": "none", "CLIPBOARD": "off", "FAKE_AUDIO": 1, "FAKE_SCREEN": "0,0,1920,1080,100", "APPS": os.path.join(self.dir, "apps")},
            "viewer": {"RELAY": nowhere, "NO_STUN": 1, "FAKE_CLIPBOARD": os.path.join(self.dir, "clip.txt"), "FAKE_FIREWALL": os.path.join(self.dir, "wall.txt"),
                       "FAKE_INPUT": os.path.join(self.dir, "input.log")},
        }.get(key, {}))
        env.update({f"PLUME_{key.upper()}_{k}": str(v) for k, v in own.items()})
        for d in ("data", "local", "roaming"):
            os.makedirs(os.path.join(self.dir, d))
        self.p = subprocess.Popen([exe], env=env, creationflags=LOW, cwd=self.dir, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        for _ in range(200):
            try:
                self.s = socket.create_connection(("127.0.0.1", port), timeout=20)
                break
            except OSError:
                if self.p.poll() is not None:
                    raise SystemExit(f"{key}: ended at its start ({self.p.returncode})")
                time.sleep(0.1)
        self.f = self.s.makefile("rw", encoding="utf-8", newline="\n")

    def ask(self, **cmd):
        try:
            self.f.write(json.dumps(cmd) + "\n")
            self.f.flush()
            return json.loads(self.f.readline() or "null")
        except (OSError, ValueError):
            return None

    def windows(self):
        found = []

        @ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
        def each(h, _):
            pid, name = w.DWORD(), ctypes.create_unicode_buffer(64)
            u.GetWindowThreadProcessId(h, ctypes.byref(pid))
            u.GetClassNameW(h, name, 64)
            style = u.GetWindowLongW(h, -16)
            if pid.value == self.p.pid and name.value == "PlumeWindow" and u.IsWindowVisible(h) and style & 0x20000:   # WS_MINIMIZEBOX
                found.append(h)
            return True

        u.EnumWindows(each, 0)
        return found

    def images(self):
        try:
            return sum(l.startswith("paint") for l in open(self.log, encoding="utf-8"))
        except OSError:
            return 0

    def alive(self):
        time.sleep(0.05)
        return self.p.poll() is None

    def end(self):
        if self.p.poll() is None:
            self.p.kill()
        self.p.wait()
        self.s.close()
        shutil.rmtree(self.dir, ignore_errors=True)
        subprocess.run(["reg", "delete", rf"HKCU\Software\PlumeMinimisedTest-{os.getpid()}", "/f"], capture_output=True, creationflags=LOW)


def round_trip(app, h):
    """(images drawn while minimised, images drawn once it is back, still there)"""
    u.ShowWindow(h, MINIMISE)
    time.sleep(0.3)
    if not u.IsIconic(h):
        return None, None, app.alive()
    before = app.images()
    for _ in range(5):
        u.InvalidateRect(h, None, False)
        time.sleep(0.06)
    # (an app that moves: it would go on by itself)
    time.sleep(0.5)
    small = app.images() - before
    before = app.images()
    u.ShowWindow(h, RESTORE)
    time.sleep(0.5)
    return small, app.images() - before, app.alive()


def pages(app):
    if app.key in PAGES:
        return PAGES[app.key]
    hits = app.ask(cmd="hits") or {}
    hits = hits.get("hits", hits) if isinstance(hits, dict) else hits
    ids = [h.get("id", "") if isinstance(h, dict) else h for h in hits] if isinstance(hits, list) else list(hits)
    return [[{"cmd": "click", "id": i}] for i in ids if str(i).startswith(("Nav", "Tab(", "Page", "Go(", "Side", "Settings", "Section"))]


def main():
    bad = 0
    for n, arg in enumerate(sys.argv[1:]):
        key, exe = arg.split("=", 1)
        app = App(key, os.path.abspath(exe), 47900 + n)
        try:
            time.sleep(1.5)
            todo = [None] + pages(app)
            print(key, "pages:", len(todo), flush=True)
            for page in todo:
                for cmd in page or []:
                    app.ask(**cmd)
                    time.sleep(0.4)
                for h in app.windows():
                    small, back, there = round_trip(app, h)
                    fine = there and small == 0 and (back or 0) > 0
                    bad += not fine
                    print("  ok  " if fine else "  FAIL", key, " ".join(str(next(reversed(c.values()))) for c in page) if page else "first page",
                          f"| images minimised {small}, back {back}" + ("" if there else f" | THE PROGRAM ENDED ({app.p.returncode})"), flush=True)
                    if not there:
                        break
                if not app.alive():
                    break
            if app.alive() and not app.windows():
                print("  FAIL", key, "no window"); bad += 1
        finally:
            app.end()
    print("failures:", bad)
    sys.exit(bool(bad))


main()
