"""Plume Boost on screen, on the imaginary PC only: a test-hook build is driven by its socket.

    python apps/boost/tests/e2e.py <plume-boost.exe built with --features test-hook> [folder for the pictures] [part]

Parts: changes (with the graphics card), looks, slow, power (Windows 11's power mode), undo (snapshots and --undo-all when something goes wrong), gpu (the crash guard, the stability test, profiles, a minimized
window); all of them, one after the other, when none is given. Each has its own port, so they can run at the same time.
A test build changes nothing on this PC. Ports 9532 to 9537. Its files are in %TEMP%\\plume-next\\boost and go away at the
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
PARTS = ["changes", "looks", "slow", "undo", "gpu", "power"]
PART = sys.argv[3] if len(sys.argv) > 3 else None
PORT = 9532 + (PARTS.index(PART) if PART else 0)
ROOT = os.path.join(tempfile.gettempdir(), "plume-next", "boost")
os.makedirs(ROOT, exist_ok=True)
DIR = tempfile.mkdtemp(prefix="e2e-", dir=ROOT)
FAKE = os.path.join(DIR, "pc")
u32 = ctypes.windll.user32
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
    def __init__(self, lang="en", theme="dark", admin=True, fake=FAKE, cards="nvidia"):
        self.fake = fake
        env = dict(os.environ, PLUME_BOOST_TEST_PORT=str(PORT), PLUME_BOOST_NOACTIVATE="1", PLUME_BOOST_FAKE=fake, PLUME_BOOST_DIR=os.path.join(fake, "data"),
                   PLUME_BOOST_FAKE_ADMIN="1" if admin else "0", PLUME_BOOST_FAKE_GPU=cards, PLUME_BOOST_BACKUP_EXE=os.path.join(DIR, "none.exe"),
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
        bmp = os.path.join(DIR, name + ".bmp")
        self.cmd("shot", file=bmp)
        if until(lambda: os.path.exists(bmp), 10):
            Image.open(bmp).convert("RGB").save(os.path.join(SHOTS, name + ".png"))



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
    ok("one restore point a day, and it is said", s["restore_points"] == 1 == len(app.pc()["restore_points"]) and "older_point: true" in (s["modal"] or ""), [s["restore_points"], s["modal"]])
    app.shot("older-point-dark")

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
    ok("a good PC is said good", s["report"]["found"] == [] and s["report"]["fine"] == 11 and s["report"]["unread"] == 2, s["report"])
    app.shot("slow-good-dark")
    before = app.pc()["writes"]

    def again(what, pred):
        app.cmd("event", what=what)
        app.cmd("repaint")
        time.sleep(0.3)
        app.click("CheckAgain")
        return app.wait(lambda s: not s["checking"] and pred(s["report"]))
    s = again("brakes", lambda r: r["found"])
    ok("everything against it is found", len(s["report"]["found"]) == 19 and len(s["report"]["know"]) == 3, s["report"])
    ok("the fast cores held at 99 % are seen", "Capped { max: 99 }" in s["report"]["found"], s["report"]["found"])
    app.shot("slow-bad-1-dark")
    app.click("BrakeSource(false, 0)")
    notes = app()["notes"]
    ok("a source opens its own page", notes[-1].startswith("open https://www.computerbase.de/"), notes[-1])
    app.click("BrakeGo(false, %d)" % next(i for i, b in enumerate(s["report"]["found"]) if b.startswith("Hog")))
    ok("a busy program leads to Task Manager", app()["notes"][-1] == "open taskmgr.exe", app()["notes"][-1])
    app.click("BrakeGo(false, %d)" % s["report"]["found"].index("NoTurbo"))
    ok("the turbo leads to the Processor page", app()["page"] == "cpu", app()["page"])
    app.shot("slow-cpu-dark")
    app.cmd("go", page="slow")
    app.click("BrakeGo(false, %d)" % s["report"]["found"].index("EnergySaver"))
    ok("the energy saver leads to Windows' power settings", app()["notes"][-1] == "open ms-settings:powersleep", app()["notes"][-1])
    app.click("BrakeGo(false, %d)" % s["report"]["found"].index("SavingMode"))
    ok("the power mode leads to the Processor page", app()["page"] == "cpu", app()["page"])
    ok("looking changes nothing", app.pc()["writes"] == before, app.pc()["writes"])
    app.cmd("go", page="slow")
    app.cmd("scroll", y=99999)
    time.sleep(0.4)
    app.click("BrakeGo(true, %d)" % next(i for i, b in enumerate(s["report"]["know"]) if b.startswith("Startup")))
    ok("what starts with Windows leads to Windows' own list", app()["notes"][-1] == "open ms-settings:startupapps", app()["notes"][-1])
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


EFFICIENCY, BALANCED, PERFORMANCE = "961cc777-2547-4f9d-8174-7d86181b8a7a", "00000000-0000-0000-0000-000000000000", "ded574b5-45a0-4f42-8737-46345c09c238"
HIGH_PLAN = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c"


def power():
    """Windows 11's power mode, on the Processor page."""
    fake = os.path.join(DIR, "pc-power")
    app = App(admin=False, fake=fake)
    app.cmd("go", page="cpu")
    s = app()
    ok("the power mode is read", s["modes"] == [BALANCED, BALANCED] and s["plan_has_modes"], [s["modes"], s["plan_has_modes"]])
    app.shot("power-dark")
    app.click('Choice("mode_ac", 2)')
    s = app.wait(lambda s: s["modes"][0] == PERFORMANCE and not s["busy"])
    ok("a choice applies at once, without administrator rights", s["modes"] == [PERFORMANCE, BALANCED] == app.pc()["modes"] and not s["modal"], [s["modes"], s["modal"], s["toast"]])
    ok("a snapshot was taken first", len(s["snapshots"]) == 1 and s["snapshots"][0]["why"] == "Processor", s["snapshots"])
    writes = app.pc()["writes"]
    app.click('Choice("mode_ac", 2)')
    time.sleep(1)
    ok("the same choice again does nothing", app.pc()["writes"] == writes)
    app.click('Choice("mode_ac", 0)')
    app.wait(lambda s: s["modes"][0] == EFFICIENCY and not s["busy"])
    app.cmd("scroll", y=99999)
    app.click('Choice("mode_dc", 0)')
    s = app.wait(lambda s: s["modes"] == [EFFICIENCY, EFFICIENCY] and not s["busy"])
    ok("on battery it has its own", s["modes"] == [EFFICIENCY, EFFICIENCY] and s["log_entries"] == 2, [s["modes"], s["log_entries"]])
    app.cmd("go", page="changes")
    app.shot("power-changes-dark")
    app.close()
    app = App(admin=False, fake=fake)
    app.cmd("go", page="changes")
    app.click("UndoTweak(0)")
    s = app.wait(lambda s: s["modal"] or not s["changed"], 5)
    if s["modal"]:
        app.click("ModalOk")
    s = app.wait(lambda s: not s["changed"] and not s["busy"])
    ok("after a restart, one Undo puts both back", s["modes"] == [BALANCED, BALANCED] and not s["log_entries"], [s["modes"], s["toast"]])

    # ---- the snapshot of before the last change (performance was on, plugged in, before efficiency) ----
    app.free()
    app.cmd("scroll", y=99999)
    time.sleep(0.4)
    app.click("SnapRestore(0)")
    s = app.wait(lambda s: s["modal"], 5)
    ok("a snapshot offers it", "power mode (plugged in)" in (s["modal"] or ""), [s["modal"], s["toast"]])
    app.shot("power-restore-dark")
    app.click("ModalOk")
    s = app.wait(lambda s: s["modes"][0] == EFFICIENCY and not s["busy"])
    ok("and puts it back", s["modes"] == [EFFICIENCY, BALANCED], [s["modes"], s["toast"]])
    app.close()

    # ---- a plan without it, then a Windows without it ----
    p = os.path.join(fake, "fake_system.json")
    pc = json.load(open(p, encoding="utf-8"))
    pc["active"] = HIGH_PLAN
    json.dump(pc, open(p, "w", encoding="utf-8"))
    app = App(fake=fake)
    app.cmd("go", page="cpu")
    app.cmd("repaint")
    time.sleep(0.4)
    ok("High performance does not use it: no choice, and it is said", not app()["plan_has_modes"] and "error" in app.click('Choice("mode_ac", 1)'))
    app.shot("power-other-plan-dark")
    app.cmd("event", what="no_modes")
    s = app.wait(lambda s: s["modes"] == [None, None], 10)
    ok("Windows 10: nothing of it", s["modes"] == [None, None] and "error" in app.click('Choice("mode_ac", 1)'), s["modes"])
    ok("it closes", app.close() == 0)
    for lang, theme in (("fr", "light"), ("de", "dark"), ("ja", "light")):
        app = App(lang, theme, fake=os.path.join(DIR, "pc-power-" + lang))
        app.cmd("go", page="cpu")
        app.shot("power-%s-%s" % (lang, theme))
        app.close()


def undo():
    """What a restore refused in part, a snapshot that is gone and a damaged undo list leave."""
    fake = os.path.join(DIR, "pc-undo")
    file, log = os.path.join(fake, "fake_system.json"), os.path.join(fake, "data", "undo.json")

    def entries():
        return [e["tweak"] for e in json.load(open(log, encoding="utf-8"))["entries"]]

    def undo_all():
        env = dict(os.environ, PLUME_BOOST_FAKE=fake, PLUME_BOOST_DIR=os.path.join(fake, "data"), PLUME_BOOST_FAKE_GPU="nvidia", PLUME_SUITE_LANG="en",
                   PLUME_BOOST_BACKUP_EXE=os.path.join(DIR, "none.exe"), PLUME_CRASH_LOG=os.path.join(DIR, "crashes.log"))
        env.pop("PLUME_BOOST_TEST_PORT", None)
        return subprocess.run([EXE, "--undo-all"], env=env, timeout=60).returncode

    def restore(app, i=0):
        """The question of snapshot `i`."""
        app.free()
        app.cmd("go", page="changes")
        for y in (99999, 99999):
            app.cmd("scroll", y=y)
            time.sleep(0.4)
        app.click("SnapRestore(%d)" % i)
        return app.wait(lambda s: s["modal"] or s["toast"], 5)

    app = App(admin=False, fake=fake)
    fresh = app.pc()
    stock = app()["gpu"]["now"]
    app.cmd("set", key="restore_point", value=False)
    app.cmd("go", page="tweaks")
    app.click("Tick(%d)" % TWEAKS.index("gamedvr_off"))
    app.click("Apply")
    app.wait(lambda s: s["modal"])
    app.click("ModalOk")
    app.wait(lambda s: s["statuses"]["gamedvr_off"] == "on" and not s["busy"])
    app.free()
    app.cmd("go", page="gpu")
    app.cmd("knob", key="power", value=next(k for k in app()["gpu"]["cards"][0]["knobs"] if k[0] == "power")[1])
    app.click("GpuTry")
    app.wait(lambda s: s["gpu"]["trying"])
    app.click("ModalOk")
    app.idle()
    app.cmd("go", page="changes")
    app.click("UndoAll")
    app.wait(lambda s: s["modal"], 5)
    app.click("ModalOk")
    s = app.wait(lambda s: not s["changed"] and not s["busy"])
    ok("a tweak and a power limit, then everything undone", not s["log_entries"] and s["gpu"]["now"] == stock, [s["changed"], s["toast"]])
    app.close()

    # ---- the driver wants rights for the power limit, only now ----
    pc = json.load(open(file, encoding="utf-8"))
    pc["gpu_refuses"] = "power"
    json.dump(pc, open(file, "w", encoding="utf-8"))
    app = App(admin=False, fake=fake)
    s = restore(app)
    ok("the snapshot of before Undo everything is offered", (s["modal"] or "").startswith("Restore"), [s["modal"], s["toast"]])
    app.click("ModalOk")
    s = app.wait(lambda s: not s["busy"] and s["statuses"]["gamedvr_off"] == "on")
    s = app.wait(lambda s: "Elevate" in (s["modal"] or ""), 5)
    ok("refused in part: the rights are asked for", "Elevate" in (s["modal"] or "") and s["gpu"]["now"] == stock, [s["modal"], s["toast"]])
    ok("what it did put back can be undone", "gamedvr_off" in s["changed"] and "gamedvr_off" in entries(), [s["changed"], entries()])
    app.shot("restore-refused-dark")

    # ---- the snapshot goes while its question is open ----
    had = entries()
    s = restore(app)
    folder = s["snapshots"][0]["dir"]
    ok("a snapshot is asked about", (s["modal"] or "").startswith("Restore"), [s["modal"], s["toast"]])
    shutil.rmtree(folder)
    app.click("ModalOk")
    s = app.wait(lambda s: not s["busy"] and "can no longer be read" in (s["toast"] or ""))
    ok("it is said, and nothing changes", "can no longer be read" in (s["toast"] or "") and entries() == had and s["log_entries"] == len(had), [s["toast"], s["modal"], entries()])
    app.shot("restore-gone-dark")
    app.close()

    # ---- the uninstaller ----
    ok("--undo-all puts it back", undo_all() == 0 and not entries())
    now = json.load(open(file, encoding="utf-8"))
    ok("the PC is as it was", now["reg"] == fresh["reg"] and now["plans"] == fresh["plans"], [k for k in fresh["reg"] if now["reg"].get(k) != fresh["reg"][k]])
    ok("nothing left: 0 again", undo_all() == 0)
    open(log, "w").write("{ damaged")
    ok("a damaged undo list is not called done", undo_all() == 1 and undo_all() == 1)
    app = App(admin=False, fake=fake)
    s = app.wait(lambda s: "undo.bad.json" in (s["toast"] or ""), 20)
    ok("the next window says it", "undo.bad.json" in (s["toast"] or ""), s["toast"])
    app.close()
    app = App(admin=False, fake=fake)
    s = app.wait(lambda s: s["toast"], 5)
    ok("once", "undo.bad.json" not in (s["toast"] or ""), s["toast"])
    app.close()
    ok("then the uninstaller may go on", undo_all() == 0)
    # (the file is deleted: a later one of the same name is told again)
    os.remove(os.path.join(fake, "data", "undo.bad.json"))
    app = App(admin=False, fake=fake)
    app.wait(lambda s: s["live"]["samples"])
    app.close()
    open(log, "w").write("{ damaged")
    ok("a list damaged later is not called done", undo_all() == 1 and undo_all() == 1)


def gpu():
    """The graphics card's own dangers: resets, a slow Windows, a minimized window, a damaged guard, Intel's waiver."""
    fake = os.path.join(DIR, "pc-gpu")
    guard = os.path.join(fake, "data", "gpu_guard.json")

    def become(**kw):
        """The imaginary PC is changed while Plume Boost is closed."""
        p = os.path.join(fake, "fake_system.json")
        pc = json.load(open(p, encoding="utf-8"))
        pc.update(kw)
        json.dump(pc, open(p, "w", encoding="utf-8"))

    def core(s):
        return s["gpu"]["now"]["knobs"]["CoreOffset"]

    def attempt(app, mhz):
        app.free()
        app.cmd("go", page="gpu")
        app.cmd("knob", key="core_offset", value=mhz)
        app.click("GpuTry")
        return app.wait(lambda s: s["gpu"]["trying"], 25)

    def kept(app, mhz):
        attempt(app, mhz)
        app.click("ModalOk")
        return app.wait(lambda s: not s["gpu"]["trying"])

    def slowest(app, secs):
        """The longest answer of the window over that time (s)."""
        end, worst = time.time() + secs, 0
        while time.time() < end:
            t = time.time()
            app()
            worst = max(worst, time.time() - t)
            time.sleep(0.05)
        return worst

    # ---- profiles: idle, then while Windows makes a restore point ----
    app = App(fake=fake)
    app.cmd("go", page="gpu")
    app.click("ProfileSave")
    s = app.wait(lambda s: s["gpu"]["profiles"])
    ok("a profile is saved", s["gpu"]["profiles"] == ["Profile 1"], s["toast"])
    app.click("ProfileSignin(0)")
    s = app.wait(lambda s: s["gpu"]["signin"])
    ok("chosen for sign-in", s["gpu"]["signin"] == "Profile 1" and "gpu_signin" in s["changed"], [s["gpu"]["signin"], s["toast"]])
    app.click("ProfileSignin(0)")
    s = app.wait(lambda s: not s["gpu"]["signin"])
    ok("and no longer", not s["gpu"]["signin"] and "gpu_signin" not in json.dumps(app.pc()["reg"]), s["toast"])
    app.close()
    become(slow_point=6000)
    app = App(fake=fake)
    app.cmd("go", page="tweaks")
    app.click("Tick(%d)" % TWEAKS.index("gamedvr_off"))
    app.click("Apply")
    app.wait(lambda s: s["modal"])
    app.click("ModalOk")
    app.cmd("go", page="gpu")
    time.sleep(3)
    s, t = app(), time.time()
    app.click("ProfileSignin(0)")
    took, now = time.time() - t, app()
    ok("At sign-in does not freeze the window during an Apply", s["busy"] and now["busy"] and took < 1.5 and not now["gpu"]["signin"], [s["busy"], now["busy"], took, now["gpu"]["signin"]])
    ok("nor does Delete", "error" in app.click("ProfileDelete(0)") and app()["gpu"]["profiles"] == ["Profile 1"])
    app.shot("gpu-profiles-busy-dark")
    app.idle()
    app.free()
    app.cmd("go", page="gpu")
    app.click("ProfileSignin(0)")
    s = app.wait(lambda s: s["gpu"]["signin"])
    ok("it works again after", s["gpu"]["signin"] == "Profile 1", s["toast"])

    # ---- a try that resets the driver, over settings that were kept ----
    s = kept(app, 100)
    ok("+100 is kept and watched", core(s) == 100 and s["gpu"]["guard"], s["gpu"]["now"])
    attempt(app, 200)
    app.click("GpuTest")
    s = app.wait(lambda s: "StressDone" in (s["modal"] or ""), 20)
    ok("the test of +200 fails and goes back to +100", "reverted: true" in (s["modal"] or "") and core(s) == 100, [s["modal"], s["gpu"]["now"]])
    app.shot("gpu-not-stable-dark")
    app.free()
    time.sleep(13)
    s = app()
    ok("+100 is not blamed for it", core(s) == 100 and s["gpu"]["guard"] and not s["gpu"]["signin_blocked"] and not s["modal"], [s["gpu"]["now"], s["gpu"]["notice"], s["modal"]])

    # ---- a test that is stopped ----
    app.cmd("go", page="gpu")
    app.click("GpuTest")
    app.wait(lambda s: s["gpu"]["stress"])
    time.sleep(0.6)
    app.click("ModalOk")
    s = app.wait(lambda s: "StressDone" in (s["modal"] or ""))
    ok("a test stopped by hand ends as stopped", "stopped: true" in (s["modal"] or "") and "reverted: false" in (s["modal"] or ""), s["modal"])
    app.shot("gpu-stopped-dark")

    # ---- minimized: nothing is read, but the guard goes on ----
    app.free()
    app.click("Min")
    time.sleep(2.5)
    a = app()["live"]["samples"]
    time.sleep(8)
    b = app()["live"]["samples"]
    ok("minimized: nothing is read", a == b, [a, b])
    app.cmd("event", what="reset")
    s = app.wait(lambda s: not s["gpu"]["guard"], 15)
    ok("the crash guard goes on: back to stock", core(s) == 0 or core(app.wait(lambda s: core(s) == 0, 3)) == 0, [s["gpu"]["now"], s["modal"]])
    ok("and the sign-in is stopped", app()["gpu"]["signin_blocked"], app()["gpu"])
    samples, t = app()["live"]["samples"], time.time()
    u32.ShowWindow(wt.HWND(app()["hwnd"]), 4)
    s = app.wait(lambda s: s["live"]["samples"] > samples, 5)
    ok("shown again: read within two seconds, from an empty curve", time.time() - t < 2 and s["live"]["cpu_points"] <= 2, [time.time() - t, s["live"]])
    app.shot("gpu-put-back-dark")
    app.free()
    attempt(app, 60)
    app.click("Min")
    s = app.wait(lambda s: not s["gpu"]["trying"], 25)
    ok("a try nobody answers goes back while minimized", not s["gpu"]["trying"] and core(app.wait(lambda s: core(s) == 0, 5)) == 0, s["gpu"]["now"])
    u32.ShowWindow(wt.HWND(app()["hwnd"]), 4)
    app.cmd("go", page="gpu")
    app.click("Monitor")
    s = app.wait(lambda s: s["gpu"]["monitor"])
    app.click("Min")
    time.sleep(1.5)
    a = app()["live"]["samples"]
    time.sleep(4)
    ok("minimized with the monitor open: read as before", app()["live"]["samples"] >= a + 3, [a, app()["live"]["samples"]])
    u32.ShowWindow(wt.HWND(app()["hwnd"]), 4)
    app.cmd("go", page="gpu")
    app.click("Monitor")
    app.close()

    # ---- Windows takes three seconds to search its log ----
    become(slow_log=3000)
    app = App(fake=fake)
    kept(app, 100)
    worst = slowest(app, 14)
    s = app()
    ok("the window answers while Windows searches its log", worst < 1.2 and s["gpu"]["guard"], worst)
    app.cmd("event", what="reset")
    # (a new try begins while the log is searched)
    until(lambda: app()["gpu"]["guard_looking"], 8)
    s = attempt(app, 120)
    ok("a try that began meanwhile is not touched", s["gpu"]["trying"] and s["modal"] == "Keep" and core(s) == 120, [s["modal"], s["gpu"]["now"]])
    time.sleep(4)
    s = app()
    ok("nor by the answer that comes late", s["gpu"]["trying"] and core(s) == 120, [s["modal"], s["gpu"]["now"]])
    app.click("ModalCancel")
    s = app.wait(lambda s: "DriverReset" in (s["modal"] or ""), 20)
    ok("undone: the reset of before the try is still blamed on +100", core(s) == 0 and not s["gpu"]["guard"], [s["modal"], s["gpu"]["now"]])
    app.close()

    # ---- the guard was being written when the PC stopped ----
    become(slow_log=0)
    set_file = os.path.join(fake, "data", "settings.json")
    st = json.load(open(set_file, encoding="utf-8"))
    st.update(gpu_signin_blocked=False, gpu_notice="", page="gpu")
    json.dump(st, open(set_file, "w", encoding="utf-8"))
    open(guard, "wb").write(bytes(300))
    app = App(fake=fake)
    s = app.wait(lambda s: s["gpu"]["signin_blocked"], 10)
    ok("a damaged guard stops the sign-in, and it is said", s["gpu"]["notice"] == "unclean_restart" and not s["gpu"]["guard"] and "without shutting down" in (s["toast"] or ""), [s["gpu"]["notice"], s["toast"]])
    ok("not that the card was put back", not s["modal"], s["modal"])
    app.shot("gpu-guard-damaged-dark")
    ok("it closes", app.close() == 0)

    # ---- Intel's waiver ----
    app = App(fake=os.path.join(DIR, "pc-arc"), cards="arc")
    app.cmd("go", page="gpu")
    stock = app()["gpu"]["now"]
    app.cmd("knob", key="core_offset", value=90)
    app.click("GpuStock")
    s = app.wait(lambda s: s["modal"])
    ok("Stock settings asks for Intel's waiver", "Waiver" in (s["modal"] or ""), s["modal"])
    app.click("ModalOk")
    app.idle()
    time.sleep(1)
    s = app()
    ok("accepted: the stock settings, not the sliders'", s["gpu"]["now"] == stock and not s["gpu"]["trying"] and not s["modal"] and not any("+90" in w for w in app.pc()["writes"] if w.startswith("gpu ")), [s["gpu"]["now"], s["modal"], app.pc()["writes"]])
    app.close()
    app = App(fake=os.path.join(DIR, "pc-arc2"), cards="arc")
    app.cmd("go", page="gpu")
    app.cmd("knob", key="core_offset", value=90)
    app.click("GpuTry")
    app.wait(lambda s: "Waiver" in (s["modal"] or ""))
    app.click("ModalOk")
    s = app.wait(lambda s: s["gpu"]["trying"])
    ok("asked by Try: the try goes on", s["gpu"]["trying"] and core(s) == 90, [s["modal"], s["gpu"]["now"]])
    app.click("ModalCancel")
    app.idle()
    app.close()

    # ---- two cards ----
    app = App(fake=os.path.join(DIR, "pc-two"), cards="nvidia,amd")
    app.cmd("go", page="gpu")
    s = app.wait(lambda s: s["live"]["card_points"] >= 6, 15)
    all_ = s["live"]["cpu_points"]
    app.click("Card(1)")
    s = app.wait(lambda s: s["live"]["card_points"] < 6, 5)
    ok("another card: its curves start empty, the processor's go on", s["live"]["card_points"] <= 2 and s["live"]["cpu_points"] >= all_, s["live"])
    ok("it closes", app.close() == 0)
    # (sentences that were in English everywhere)
    app = App("fr", "light", fake=os.path.join(DIR, "pc-arc-fr"), cards="arc")
    app.cmd("go", page="gpu")
    app.click("GpuStock")
    app.shot("gpu-waiver-fr-light")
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
