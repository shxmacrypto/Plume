"""Plume Boost on screen, on the imaginary PC only: a test-hook build is driven by its socket.

    python apps/boost/tests/e2e.py <plume-boost.exe built with --features test-hook> [folder for the pictures] [part]

Parts: changes (with the graphics card), looks, slow; all of them, one after the other, when none is given. Each has its
own port, so they can run at the same time.
A test build changes nothing on this PC. Ports 9532 to 9534. Its files are in %TEMP%\\plume-next\\boost and go away at the
end; only the windows it started are closed, by PID."""
import ctypes
import ctypes.wintypes as wt
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time

sys.stdout.reconfigure(encoding="utf-8")
EXE = os.path.abspath(sys.argv[1])
SHOTS = os.path.abspath(sys.argv[2]) if len(sys.argv) > 2 else None
PARTS = ["changes", "looks", "slow"]
PART = sys.argv[3] if len(sys.argv) > 3 else None
PORT = 9532 + (PARTS.index(PART) if PART else 0)
ROOT = os.path.join(tempfile.gettempdir(), "plume-next", "boost")
os.makedirs(ROOT, exist_ok=True)
DIR = tempfile.mkdtemp(prefix="e2e-", dir=ROOT)
FAKE = os.path.join(DIR, "pc")
u32, g32, k32 = ctypes.windll.user32, ctypes.windll.gdi32, ctypes.windll.kernel32
good, bad = 0, []
started = []


def ok(name, cond, found=""):
    global good
    if cond:
        good += 1
    else:
        bad.append(name)
    print(("ok   " if cond else "FAIL ") + name + ("" if cond else "   %s" % (found,)), flush=True)


def until(f, secs=15):
    end = time.time() + secs
    while True:
        v = f()
        if v or time.time() > end:
            return v
        time.sleep(0.15)


class App:
    def __init__(self, lang="en", theme="dark", admin=True, fake=FAKE):
        self.fake = fake
        env = dict(os.environ, PLUME_BOOST_TEST_PORT=str(PORT), PLUME_BOOST_NOACTIVATE="1", PLUME_BOOST_FAKE=fake, PLUME_BOOST_DIR=os.path.join(fake, "data"),
                   PLUME_BOOST_FAKE_ADMIN="1" if admin else "0", PLUME_BOOST_FAKE_GPU="nvidia", PLUME_BOOST_BACKUP_EXE=os.path.join(DIR, "none.exe"),
                   PLUME_BOOST_STRESS_SECS="3", PLUME_SUITE_LANG=lang, PLUME_SUITE_THEME=theme, PLUME_CRASH_LOG=os.path.join(DIR, "crashes.log"))
        if not admin:
            env.pop("PLUME_BOOST_FAKE_ADMIN")
        self.p = subprocess.Popen([EXE], env=env)
        started.append(self.p)

        def link():
            try:
                return socket.create_connection(("127.0.0.1", PORT), timeout=40)
            except OSError:
                return None
        self.f = until(link, 30).makefile("rw", encoding="utf-8", newline="\n")
        self.cmd("set", key="backup", value=False)
        self.idle()

    def cmd(self, cmd, **kw):
        self.f.write(json.dumps(dict(kw, cmd=cmd)) + "\n")
        self.f.flush()
        return json.loads(self.f.readline())

    def __call__(self):
        return self.cmd("state")

    def free(self):
        """Closes the question or the result in front."""
        for _ in range(3):
            if not self()["modal"]:
                return
            self.cmd("key", vk=0x1B)
            time.sleep(0.3)

    def click(self, i):
        r = self.cmd("click", id=i)
        if "error" in r:
            # the page may not have been drawn since the last change
            self.cmd("repaint")
            time.sleep(0.4)
            r = self.cmd("click", id=i)
        return r

    def wait(self, pred, secs=15):
        return until(lambda: (lambda s: s if pred(s) else None)(self()), secs) or self()

    def idle(self):
        time.sleep(0.2)
        return self.wait(lambda s: not s["busy"], 40)

    def pc(self):
        return json.load(open(os.path.join(self.fake, "fake_system.json"), encoding="utf-8"))

    def kill(self):
        """The program is ended at once, as by a crash."""
        subprocess.run(["taskkill", "/PID", str(self.p.pid), "/F"], capture_output=True)
        self.p.wait(10)

    def close(self):
        u32.PostMessageW(wt.HWND(self()["hwnd"]), 0x10, 0, 0)
        try:
            return self.p.wait(15)
        except subprocess.TimeoutExpired:
            return None

    def shot(self, name):
        if not SHOTS:
            return
        from PIL import Image
        os.makedirs(SHOTS, exist_ok=True)
        time.sleep(0.6)
        h, r = wt.HWND(self()["hwnd"]), wt.RECT()
        u32.GetWindowRect(h, ctypes.byref(r))
        w, hh = r.right - r.left, r.bottom - r.top
        dc = u32.GetDC(h)
        mem = g32.CreateCompatibleDC(dc)
        bmp = g32.CreateCompatibleBitmap(dc, w, hh)
        g32.SelectObject(mem, bmp)
        u32.PrintWindow(h, mem, 2)
        buf = ctypes.create_string_buffer(w * hh * 4)
        head = (ctypes.c_byte * 40).from_buffer_copy(b"".join([(40).to_bytes(4, "little"), w.to_bytes(4, "little"), (-hh).to_bytes(4, "little", signed=True), (1).to_bytes(2, "little"), (32).to_bytes(2, "little"), bytes(24)]))
        g32.GetDIBits(mem, bmp, 0, hh, buf, ctypes.byref(head), 0)
        Image.frombuffer("RGBA", (w, hh), buf, "raw", "BGRA", 0, 1).convert("RGB").save(os.path.join(SHOTS, name + ".png"))
        g32.DeleteObject(bmp)
        g32.DeleteDC(mem)
        u32.ReleaseDC(h, dc)


TWEAKS = ["plan_ultimate", "plan_high", "plan_balanced", "game_mode", "hags", "windowed_opt", "vrr", "gamedvr_off"]


def changes():
    app = App()
    ok("the imaginary PC only", app()["test"] is True)
    fresh = app.pc()

    # ---- a change, and Windows that undoes it ----
    app.cmd("go", page="tweaks")
    app.click("Tick(%d)" % TWEAKS.index("gamedvr_off"))
    ok("one change waits", app()["to_apply"] == ["gamedvr_off"], app()["to_apply"])
    app.click("Apply")
    app.wait(lambda s: s["modal"])
    app.click("ModalOk")
    s = app.wait(lambda s: s["statuses"]["gamedvr_off"] == "on" and not s["busy"])
    ok("it is made", s["statuses"]["gamedvr_off"] == "on" and s["changed"], [s["modal"], s["toast"]])
    ok("nothing was undone yet", not s["drifted"], s["drifted"])
    app.free()
    app.cmd("event", what="update")
    app.cmd("go", page="overview")
    s = app.wait(lambda s: s["drifted"], 40)
    ok("an update of Windows that undoes it is seen", s["drifted"], s["statuses"]["gamedvr_off"])
    app.shot("undid-overview-dark")
    app.cmd("event", what="slow")
    s = app.wait(lambda s: s["rates"]["screens"], 20)
    app.cmd("repaint")
    ok("a screen at 60 Hz that can do 144 is said", app.click("DisplaySettings(0)").get("ok") and s["rates"]["memory"] == [2666, 3200], s["rates"])
    app.shot("slower-dark")
    app.cmd("go", page="changes")
    app.shot("undid-changes-dark")
    app.click("ApplyAgain")
    s = app.wait(lambda s: s["modal"], 5)
    if s["modal"]:
        app.click("ModalOk")
    s = app.wait(lambda s: s["statuses"]["gamedvr_off"] == "on" and not s["drifted"] and not s["busy"])
    ok("Apply again puts it back in place", s["statuses"]["gamedvr_off"] == "on" and not s["drifted"], [s["drifted"], s["toast"]])

    # ---- everything undone: the PC as it was ----
    app.free()
    app.cmd("go", page="changes")
    app.click("UndoAll")
    app.wait(lambda s: s["modal"], 5)
    app.click("ModalOk")
    s = app.wait(lambda s: not s["changed"] and not s["busy"])
    now = app.pc()
    ok("Undo everything gives the PC back as it was", not s["changed"] and all(now[k] == fresh[k] for k in ("reg", "plans") if k in fresh), [k for k in fresh if now.get(k) != fresh[k]])

    # ---- the graphics card: a try, and the program that dies during it ----
    app.free()
    app.cmd("go", page="gpu")
    stock = app()["gpu"]["now"]
    app.cmd("knob", key="core_offset", value=60)
    app.click("GpuTry")
    s = app.wait(lambda s: s["gpu"]["trying"])
    if not s["gpu"]["trying"] and s["modal"]:
        app.click("ModalOk")
        s = app.wait(lambda s: s["gpu"]["trying"])
    ok("a try asks whether to keep it", s["gpu"]["trying"] and s["modal"] == "Keep" and s["gpu"]["guard"], [s["modal"], s["toast"]])
    app.shot("gpu-keep-dark")
    app.kill()
    app = App()
    s = app.wait(lambda s: s["gpu"]["now"] == stock and not s["gpu"]["guard"], 20)
    ok("killed during the try: the next start puts the card back", s["gpu"]["now"] == stock and not s["gpu"]["guard"], s["gpu"])
    ok("and says why", "before you said to keep" in (s["toast"] or ""), s["toast"])
    ok("with nothing left to undo", not s["changed"] and not s["log_entries"], s["log_entries"])
    app.cmd("go", page="gpu")
    app.shot("gpu-not-kept-dark")

    # ---- a try nobody answers ----
    app.cmd("knob", key="core_offset", value=60)
    app.click("GpuTry")
    app.wait(lambda s: s["gpu"]["trying"])
    app.click("ModalCancel")
    s = app.wait(lambda s: s["gpu"]["now"] == stock and not s["gpu"]["guard"] and not s["busy"])
    ok("No puts the card back", s["gpu"]["now"] == stock and not s["gpu"]["guard"], s["gpu"]["now"])
    ok("it closes", app.close() == 0)

    # ---- a driver that refuses half of it ----
    p = os.path.join(FAKE, "fake_system.json")
    pc = json.load(open(p, encoding="utf-8"))
    pc["gpu_refuses"] = "power"
    json.dump(pc, open(p, "w", encoding="utf-8"))
    app = App()
    app.cmd("go", page="gpu")
    s = app()
    lim = next(k for k in s["gpu"]["cards"][0]["knobs"] if k[0] == "power")
    app.cmd("knob", key="core_offset", value=60)
    app.cmd("knob", key="power", value=lim[2])
    app.click("GpuTry")
    s = app.idle()
    s = app.wait(lambda s: s["toast"] or s["modal"], 5)
    ok("a card that refuses one setting keeps none of them", s["gpu"]["now"] == stock and not s["gpu"]["guard"] and not s["gpu"]["trying"], [s["gpu"]["now"], s["toast"], s["modal"]])
    ok("and it is said, without asking again for rights it has", s["toast"] and not s["modal"], [s["toast"], s["modal"]])
    app.shot("gpu-refused-dark")
    ok("it closes", app.close() == 0)

    # ---- without administrator rights ----
    app = App(admin=False, fake=os.path.join(DIR, "pc2"))
    app.cmd("go", page="tweaks")
    app.click("Tick(%d)" % TWEAKS.index("hags"))
    app.click("Apply")
    s = app.wait(lambda s: s["modal"])
    ok("a change of the whole PC asks for the rights first", "Elevate" in (s["modal"] or "") or "Confirm" in (s["modal"] or ""), s["modal"])
    ok("nothing is changed before", s["statuses"]["hags"] != "on" and not s["changed"])
    app.click("ModalCancel")
    app.close()


def looks():
    for lang, theme in (("fr", "light"), ("de", "dark")):
        f = os.path.join(DIR, "pc-" + lang)
        app = App(lang, theme, fake=f)
        app.cmd("go", page="tweaks")
        app.click("Tick(%d)" % TWEAKS.index("gamedvr_off"))
        app.click("Apply")
        app.wait(lambda s: s["modal"])
        app.click("ModalOk")
        app.wait(lambda s: s["statuses"]["gamedvr_off"] == "on" and not s["busy"])
        app.free()
        app.cmd("event", what="update")
        app.cmd("event", what="slow")
        app.wait(lambda s: s["drifted"] and s["rates"]["screens"], 40)
        app.cmd("go", page="overview")
        app.shot("undid-overview-%s-%s" % (lang, theme))
        app.cmd("go", page="changes")
        app.shot("undid-changes-%s-%s" % (lang, theme))
        app.cmd("set", key="gpu_notice", value="not_kept")
        app.cmd("go", page="gpu")
        app.shot("gpu-not-kept-%s-%s" % (lang, theme))
        app.close()


def slow():
    """What slows this PC."""
    app = App(fake=os.path.join(DIR, "pc-slow"))
    ok("nothing is looked at before the page is opened", app()["report"] is None and not app()["checking"])
    app.cmd("go", page="slow")
    s = app.wait(lambda s: s["report"])
    ok("a good PC is said good", s["report"]["found"] == [] and s["report"]["fine"] == 10 and s["report"]["unread"] == 2, s["report"])
    app.shot("slow-good-dark")
    before = app.pc()["writes"]

    def again(what, pred):
        app.cmd("event", what=what)
        app.cmd("repaint")
        time.sleep(0.3)
        app.click("CheckAgain")
        return app.wait(lambda s: not s["checking"] and pred(s["report"]))
    s = again("brakes", lambda r: r["found"])
    ok("everything against it is found", len(s["report"]["found"]) == 17 and len(s["report"]["know"]) == 2, s["report"])
    ok("the fast cores held at 99 % are seen", "Capped { max: 99 }" in s["report"]["found"], s["report"]["found"])
    app.shot("slow-bad-1-dark")
    app.click("BrakeSource(false, 0)")
    notes = app()["notes"]
    ok("a source opens its own page", notes[-1].startswith("open https://www.computerbase.de/"), notes[-1])
    app.click("BrakeGo(%d)" % next(i for i, b in enumerate(s["report"]["found"]) if b.startswith("Hog")))
    ok("a busy program leads to Task Manager", app()["notes"][-1] == "open taskmgr.exe", app()["notes"][-1])
    app.click("BrakeGo(%d)" % s["report"]["found"].index("NoTurbo"))
    ok("the turbo leads to the Processor page", app()["page"] == "cpu", app()["page"])
    app.shot("slow-cpu-dark")
    ok("looking changes nothing", app.pc()["writes"] == before, app.pc()["writes"])
    app.cmd("go", page="slow")
    s = again("blind", lambda r: r["unread"])
    ok("what could not be read is said, not called fine", s["report"]["unread"] == 9, s["report"])
    app.shot("slow-blind-dark")
    ok("it closes", app.close() == 0)
    for lang, theme in (("fr", "light"), ("de", "dark"), ("ja", "light")):
        app = App(lang, theme, fake=os.path.join(DIR, "pc-slow-" + lang))
        app.cmd("event", what="brakes")
        app.cmd("go", page="slow")
        app.wait(lambda s: s["report"])
        time.sleep(0.3)
        high = app()["content_h"]
        for i in range(12):
            if i * 480 > high:
                break
            app.cmd("scroll", y=i * 480)
            app.shot("slow-%s-%s-%02d" % (lang, theme, i))
        app.close()


try:
    for part in [PART] if PART else PARTS:
        globals()[part]()
    ok("nothing crashed", not os.path.exists(os.path.join(DIR, "crashes.log")))
except Exception:  # noqa: BLE001
    import traceback
    ok("the test ran to its end", False, traceback.format_exc())
finally:
    for p in started:
        if p.poll() is None:
            subprocess.run(["taskkill", "/PID", str(p.pid), "/F"], capture_output=True)
            p.wait(10)
    time.sleep(0.5)
    shutil.rmtree(DIR, ignore_errors=True)
print("%d ok, %d failed" % (good, len(bad)))
sys.exit(1 if bad else 0)
