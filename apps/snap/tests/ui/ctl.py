"""Drives a Plume Snap test build (cargo build --profile fast -p plume-snap --features plume-snap/test-hook) through its
test socket. Its screens are made up and lie just above the real desktop (a strip of them is on it, or Windows would not draw
their windows at all), its folders, registry keys, clipboard and
sound are not the real ones, and it never takes the keyboard: the PC can be used meanwhile."""
import json, os, shutil, socket, subprocess, sys, tempfile, time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", "..", ".."))
SHOTS = os.environ.get("PLUME_SNAP_SHOTS") or os.path.join(tempfile.gettempdir(), "plume-snap-shots")
REG = r"Software\PlumeSnapTest"
# the main screen, and one on its left at another scale. The scripts speak of a desktop where the main one is at
# (5000, 5000); it really is at (0, -1000), so that coordinates are negative too
SCREENS = [(5000, 5000, 1920, 1080, 100), (3080, 4900, 1920, 1200, 150)]
SHIFT = (-5000, -6000)


def moved(v, dx, dy):
    """The rectangles of an answer, back on the desktop of the scripts."""
    if isinstance(v, list):
        return [moved(x, dx, dy) for x in v]
    if not isinstance(v, dict):
        return v
    v = {k: moved(x, dx, dy) for k, x in v.items()}
    for k in ("rect", "area"):
        r = v.get(k)
        if isinstance(r, dict) and "w" in r:
            v[k] = [r["x"] + dx, r["y"] + dy, r["w"], r["h"]]
        elif isinstance(r, list) and len(r) == 4 and "hwnd" in v:
            v[k] = [r[0] + dx, r[1] + dy, r[2], r[3]]
    return v


def exe():
    t = os.environ.get("CARGO_TARGET_DIR") or os.path.join(ROOT, "target")
    return os.environ.get("PLUME_SNAP_EXE") or os.path.join(t, "fast", "plume-snap.exe")


class App:
    def __init__(self, args=(), port=None, data=None, screens=SCREENS, env=None, keep=False):
        os.makedirs(SHOTS, exist_ok=True)
        self.dir = data or os.path.join(tempfile.gettempdir(), "plume-snap-test-%d" % os.getpid())
        if not keep:
            shutil.rmtree(self.dir, ignore_errors=True)
        os.makedirs(os.path.join(self.dir, "data"), exist_ok=True)
        if port is None:
            # (a free one each time: two scripts at once must not drive each other's program)
            with socket.socket() as free:
                free.bind(("127.0.0.1", 0))
                port = free.getsockname()[1]
        e = {k: v for k, v in os.environ.items() if not k.startswith("PLUME_SNAP_") or k in ("PLUME_SNAP_RECORD_PATH",)}
        e.update(PLUME_SNAP_TEST_PORT=str(port), PLUME_SNAP_DIR=self.dir, PLUME_SNAP_NOACTIVATE="1", PLUME_SNAP_HOTKEYS="none",
                 PLUME_SNAP_RUN_KEY=REG + r"\Run", PLUME_SNAP_KEYBOARD_KEY=REG + r"\Keyboard", PLUME_SNAP_CLIPBOARD="off",
                 PLUME_SNAP_FAKE_AUDIO="1", PLUME_SNAP_FAKE_SCREEN=";".join("%d,%d,%d,%d,%d" % (x + SHIFT[0], y + SHIFT[1], w, h, k) for x, y, w, h, k in screens), PLUME_SNAP_APPS=os.path.join(self.dir, "apps"),
                 PLUME_SUITE_LANG="en", PLUME_SUITE_THEME="light", PLUME_SUITE_GLASS="0", PLUME_SUITE_SCALE="1.0")
        e.update(env or {})
        self.p = subprocess.Popen([exe(), *args], env=e)
        for _ in range(150):
            try:
                self.s = socket.create_connection(("127.0.0.1", port), timeout=60)
                break
            except OSError:
                if self.p.poll() is not None:
                    raise SystemExit("plume-snap ended: %s" % self.p.returncode)
                time.sleep(0.1)
        self.f = self.s.makefile("rw", encoding="utf-8", newline="\n")

    def __call__(self, cmd, **kw):
        kw["cmd"] = cmd
        if "x" in kw and "y" in kw:
            kw["x"], kw["y"] = kw["x"] + SHIFT[0], kw["y"] + SHIFT[1]
        self.f.write(json.dumps(kw) + "\n")
        self.f.flush()
        return moved(json.loads(self.f.readline()), -SHIFT[0], -SHIFT[1])

    def until(self, what, secs=15):
        """Waits for `what()` to be true; its last value."""
        end = time.time() + secs
        while True:
            v = what()
            if v or time.time() > end:
                return v
            time.sleep(0.05)

    def click(self, id, **kw):
        r = self.until(lambda: (lambda r: r if "ok" in r else None)(self("click", id=id, **kw)), 3) or {}
        time.sleep(0.15)
        return r

    def windows(self, what):
        return [w for w in self("windows") if w["what"] == what]

    def freeze(self, *args):
        self("ask", args=list(args or ["--area"]))
        return self.until(lambda: self.windows("over"), 10)

    def drag(self, a, b, **kw):
        """On the frozen screen, in pixels of the made-up desktop."""
        self("mouse", do="move", x=a[0], y=a[1], **kw)
        self("mouse", do="down", x=a[0], y=a[1], **kw)
        for i in range(1, 7):
            self("mouse", do="move", x=a[0] + (b[0] - a[0]) * i / 6, y=a[1] + (b[1] - a[1]) * i / 6, **kw)
        self("mouse", do="up", x=b[0], y=b[1], **kw)
        time.sleep(0.05)

    def shot(self, name, what="main", n=0):
        """The picture of one of its own windows, asked to the window itself (PrintWindow)."""
        time.sleep(0.35)
        w = self.windows(what)
        if len(w) <= n:
            return None
        out = os.path.join(SHOTS, name + ".png")
        subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", os.path.join(HERE, "printwindow.ps1"),
                        "-Hwnd", str(w[n]["hwnd"]), "-Out", out], capture_output=True)
        return out if os.path.exists(out) else None

    def saved(self):
        d = os.path.join(self.dir, "Pictures", "Plume Snap")
        return sorted(os.path.join(d, f) for f in os.listdir(d)) if os.path.isdir(d) else []

    def close(self):
        """Its own quit; the process started here is ended if it does not answer."""
        try:
            self("ask", args=["--quit"])
            self.p.wait(8)
        except Exception:
            self.p.terminate()
            self.p.wait(8)
        finally:
            self.s.close()

    def clean(self):
        shutil.rmtree(self.dir, ignore_errors=True)


def forget_registry():
    import winreg
    for k in (REG + r"\Run", REG + r"\Keyboard", REG):
        try:
            winreg.DeleteKey(winreg.HKEY_CURRENT_USER, k)
        except OSError:
            pass


def reg(key, name):
    import winreg
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, REG + "\\" + key) as k:
            return winreg.QueryValueEx(k, name)[0]
    except OSError:
        return None


bad = []


def check(name, ok, seen=""):
    print(("ok   " if ok else "FAIL ") + name + ("" if ok else "   -> %s" % (seen,)), flush=True)
    if not ok:
        bad.append(name)
    return ok


def end():
    print("== %s" % ("all good" if not bad else "%d failed: %s" % (len(bad), ", ".join(bad))))
    sys.exit(1 if bad else 0)
