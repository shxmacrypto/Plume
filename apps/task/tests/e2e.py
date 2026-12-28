"""Plume Task on screen, on programs of its own: a test-hook build is driven by its socket.

    python apps/task/tests/e2e.py <plume-task.exe built with --features test-hook> [folder for the pictures]

It starts a small window made here (PlumeTaskDummy.exe) that stops answering when asked, and ends only that one, by its
PID. The Explorer of this PC is never ended: a test build writes what it would do in explorer.txt (on a desktop without
one, those steps are left out). The startup page reads a key of the test. Port 9531. Its files are in %TEMP%\\plume-next\\task and go away at the end."""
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
import winreg

sys.stdout.reconfigure(encoding="utf-8")
EXE = os.path.abspath(sys.argv[1])
SHOTS = os.path.abspath(sys.argv[2]) if len(sys.argv) > 2 else None
PORT = 9531
KEY = r"Software\PlumeTaskE2E"
ROOT = os.path.join(tempfile.gettempdir(), "plume-next", "task")
os.makedirs(ROOT, exist_ok=True)
DIR = tempfile.mkdtemp(prefix="e2e-", dir=ROOT)
DUMMY = os.path.join(DIR, "PlumeTaskDummy.exe")
SOURCE = r'''
using System; using System.IO; using System.Threading; using System.Windows.Forms;
static class P {
  [STAThread] static void Main(string[] a) {
    string dir = AppDomain.CurrentDomain.BaseDirectory;
    if (a.Length > 0 && a[0] == "said") { File.WriteAllText(Path.Combine(dir, "said.txt"), string.Join("|", a) + "|" + Environment.CurrentDirectory);
      File.AppendAllText(Path.Combine(dir, "count.txt"), a[a.Length - 1] + "\n"); return; }
    var f = new Form { Text = "Plume Task dummy", Width = 320, Height = 160, StartPosition = FormStartPosition.Manual, Left = 60, Top = 60 };
    var t = new System.Windows.Forms.Timer { Interval = 100 };
    // while the file "hang" is there, the window answers nothing
    t.Tick += (s, e) => { while (File.Exists(Path.Combine(dir, "hang"))) Thread.Sleep(50); };
    t.Start(); Application.Run(f);
  }
}'''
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


def alive(pid):
    h = k32.OpenProcess(0x1000, False, pid)
    if not h:
        return False
    code = ctypes.c_ulong()
    k32.GetExitCodeProcess(h, ctypes.byref(code))
    k32.CloseHandle(h)
    return code.value == 259


class App:
    def __init__(self, lang="en", theme="dark", args=(), samples=2):
        self.data = os.path.join(DIR, "data")
        os.makedirs(os.path.join(DIR, "startup"), exist_ok=True)
        env = dict(os.environ, PLUME_TASK_TEST_PORT=str(PORT), PLUME_TASK_NOACTIVATE="1", PLUME_TASK_DIR=self.data, PLUME_TASK_STARTUP_KEY=KEY,
                   PLUME_TASK_STARTUP_DIR=os.path.join(DIR, "startup"), PLUME_SUITE_LANG=lang, PLUME_SUITE_THEME=theme, PLUME_CRASH_LOG=os.path.join(DIR, "crashes.log"))
        self.p = subprocess.Popen([EXE, *args], env=env)
        started.append(self.p)

        def link():
            try:
                return socket.create_connection(("127.0.0.1", PORT), timeout=40)
            except OSError:
                return None
        self.f = until(link, 30).makefile("rw", encoding="utf-8", newline="\n")
        until(lambda: self()["samples"] >= samples)

    def cmd(self, cmd, **kw):
        self.f.write(json.dumps(dict(kw, cmd=cmd)) + "\n")
        self.f.flush()
        return json.loads(self.f.readline())

    def __call__(self):
        return self.cmd("state")

    def click(self, i):
        r = self.cmd("click", id=i)
        end = time.time() + 3
        while "error" in r and time.time() < end:  # not drawn yet since the last change
            time.sleep(0.1)
            r = self.cmd("click", id=i)
        return r

    def wait(self, pred, secs=15):
        return until(lambda: (lambda s: s if pred(s) else None)(self()), secs) or self()

    def close(self):
        u32.PostMessageW(wt.HWND(self()["hwnd"]), 0x10, 0, 0)
        try:
            return self.p.wait(10)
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


def row(s, pid=None, key=None):
    """The line of a process, or of a program."""
    return next((r for r in s["rows"] if (pid and r.get("pid") == pid) or (key and key in (r.get("key") or ""))), {})


def count(word):
    """How many times the dummy was started with this last argument."""
    try:
        return open(os.path.join(DIR, "count.txt")).read().split().count(word)
    except OSError:
        return 0


def end_task(app):
    """End task on two processes, one of them out of reach; and on what is never ended (the dialog only, nobody says OK)."""
    two = [subprocess.Popen([DUMMY]) for _ in range(2)]
    started.extend(two)
    app.cmd("type", text="PlumeTaskDummy")
    app.wait(lambda s: row(s, key="plumetaskdummy.exe").get("procs") == 2)
    app.cmd("pretend_blocked", pid=two[0].pid, why="system")
    app.click("Row(1)")
    app.click("EndTask")
    s = app.wait(lambda s: s["modal"])
    ok("one of the two can't be ended", s["modal"].count("Ok(())") == 1 and s["modal"].count("Err(System)") == 1, s["modal"])
    app.click("ModalOk")
    ok("the other one is ended", until(lambda: not alive(two[1].pid)) and alive(two[0].pid))
    s = app.wait(lambda s: s["toast"])
    ok("and it is not said that the program was", "refused" in (s["toast"] or ""), s["toast"])
    two[0].kill()  # (started just above)
    app.cmd("type", text="")
    app.wait(lambda s: s["groups"] > 5)
    app.cmd("select_pid", pid=app.p.pid)
    app.cmd("key", vk=0x2E)
    s = app.wait(lambda s: s["modal"])
    ok("Plume Task does not call itself a part of Windows", "Err(Own)" in (s["modal"] or ""), s["modal"])
    app.cmd("key", vk=0x1B)
    app.cmd("type", text="svchost")
    app.wait(lambda s: row(s, key="svchost.exe"))
    i = next(i for i, r in enumerate(app()["rows"]) if "svchost" in (r.get("key") or ""))
    app.click("Row(%d)" % i)
    app.cmd("key", vk=0x2E)
    s = app.wait(lambda s: s["modal"])
    ok("the hosts of Windows' services stay", (s["modal"] or "").count("Err(Service)") > 5 and "Ok(())" not in s["modal"], (s["modal"] or "")[:300])
    app.cmd("key", vk=0x1B)
    app.cmd("type", text="memory compression")
    s = app.wait(lambda s: s["rows"])
    if s["rows"]:
        app.click("Row(%d)" % (len(s["rows"]) - 1))
        app.cmd("key", vk=0x2E)
        s = app.wait(lambda s: s["modal"])
        ok("Memory Compression is not called a service", "Err(System)" in (s["modal"] or ""), s["modal"])
        app.cmd("key", vk=0x1B)
    app.cmd("type", text="")


def run_once(app):
    """Run new task, when finding the file takes long (a server that is off): the window answers, and starts it once."""
    app.cmd("pretend_slow", ms=1500)
    app.click("RunTask")
    app.cmd("type", text="%s said once" % DUMMY)
    app.click("ModalOk")
    began = time.time()
    app.cmd("click", id="ModalOk")
    app.cmd("key", vk=0x0D)
    app.cmd("key", vk=0x0D)
    s = app()
    ok("the window answers while the file is looked for", time.time() - began < 1 and s["run_busy"] and s["modal"], [time.time() - began, s["run_busy"], s["modal"]])
    time.sleep(0.3)
    ok("Run is off meanwhile, Cancel is not", [h["id"] for h in app.cmd("hits") if h["id"].startswith("Modal")] == ["ModalCancel"], app.cmd("hits"))
    s = app.wait(lambda s: not s["modal"])
    time.sleep(2)
    ok("Run and Enter again: started once", s["modal"] is None and count("once") == 1, [s["modal"], count("once")])
    # Cancel, then a new dialog: the answer of the first one does not close it
    app.click("RunTask")
    app.cmd("type", text="%s said late" % DUMMY)
    app.click("ModalOk")
    app.click("ModalCancel")
    app.cmd("key", vk=0x4E, ctrl=True)
    ok("a new dialog waits for nothing", app()["modal"] and not app()["run_busy"])
    until(lambda: count("late"))
    time.sleep(1)
    ok("a late answer leaves the new dialog open", count("late") == 1 and (app()["modal"] or "").startswith("Run"), [count("late"), app()["modal"]])
    # nothing found: the button works again
    app.cmd("pretend_slow", ms=0)
    app.cmd("type", text=r"Z:\nothing\again.exe")
    app.click("ModalOk")
    s = app.wait(lambda s: "again.exe" in (s["toast"] or ""))
    ok("after a failure it can be tried again", "again.exe" in (s["toast"] or "") and not s["run_busy"] and s["modal"], [s["toast"], s["modal"]])
    app.cmd("type", text='""')
    app.click("ModalOk")
    s = app.wait(lambda s: not s["run_busy"])
    ok("a line that names nothing leaves the dialog", s["modal"] and not s["run_busy"], s["modal"])
    app.cmd("key", vk=0x1B)


def minimized(app):
    app.cmd("set", key="interval", value=500)
    app.wait(lambda s: s["hist_len"] >= 5)
    h = wt.HWND(app()["hwnd"])
    u32.ShowWindowAsync(h, 7)
    until(lambda: u32.IsIconic(h))
    before = app()["samples"]
    s = app.wait(lambda s: s["samples"] >= before + 8)
    ok("minimized: the graphs go on, the graphics are not drawn as 0 %", s["hist_len"] >= 8 and s["hist_gpu"] == [], [s["hist_len"], s["hist_gpu"]])
    u32.ShowWindowAsync(h, 4)
    until(lambda: not u32.IsIconic(h))
    s = app.wait(lambda s: not s["sys"]["has_gpu"] or s["hist_gpu"])
    ok("back: only what was read since", len(s["hist_gpu"]) < 5 and s["hist_len"] > len(s["hist_gpu"]) + 5, [s["hist_len"], s["hist_gpu"]])
    app.cmd("set", key="interval", value=1000)


def opened_again():
    """What the window shows when it opens: the startup list, and real numbers even when refreshing is paused."""
    with winreg.CreateKey(winreg.HKEY_CURRENT_USER, KEY + r"\Run") as k:
        winreg.SetValueEx(k, "Dummy", 0, winreg.REG_SZ, '"%s" said' % DUMMY)
    app = App()
    app.cmd("go", page="startup")
    app.wait(lambda s: s["startup"])
    app.cmd("set", key="interval", value=0)
    app.close()
    app = App(samples=1)
    s = app.wait(lambda s: s["startup"])
    ok("closed on Startup apps: the list is read again", s["page"] == "startup" and [e["id"] for e in s["startup"] or []] == ["Dummy"], [s["page"], s["startup"]])
    s = app.wait(lambda s: s["samples"] >= 2, 4)
    ok("paused: a second reading gives the rates, and the sentence", s["samples"] == 2 and s["summary"] and s["hist_len"] == 1, [s["samples"], s["summary"], s["hist_len"]])
    time.sleep(3)
    s = app()
    ok("then it is paused", s["samples"] == 2, s["samples"])
    ok("nobody is named at 0 %", " 0 %" not in s["summary"]["detail"], s["summary"])
    h = wt.HWND(s["hwnd"])
    u32.ShowWindowAsync(h, 7)
    until(lambda: u32.IsIconic(h))
    u32.ShowWindowAsync(h, 4)
    s = app.wait(lambda s: s["samples"] >= 3, 4)
    time.sleep(2)
    # (nothing was read meanwhile: the programs still have what their rates are counted from)
    ok("paused, minimized and back: read once more, then paused", app()["samples"] == 3 and " 0 %" not in s["summary"]["detail"], [app()["samples"], s["summary"]])
    # the restart as administrator says which account asks (a test build writes the request, and Windows says no)
    app.cmd("pretend_refuse", on=True)
    app.click("StartToggle(0)")
    app.wait(lambda s: s["modal"])
    app.click("ModalOk")
    asked = os.path.join(app.data, "elevate.txt")
    line = until(lambda: os.path.exists(asked) and open(asked).read()) or ""
    args = line.splitlines()[0][len("args="):].split() if line else []
    ok("the account that asks is given", args[:3] == ["--page", "startup", "--user"] and args[3].startswith("S-1-5-"), line)
    app.close()
    for user, want in ((args[3], ["Dummy"]), ("S-1-5-21-x", []), ("S-1-5-21-1-2-3-4294967295", [])):
        app = App(args=["--page", "startup", "--user", user], samples=1)
        s = app.wait(lambda s: s["startup"] is not None)
        ok("its entries, or none at all (%s)" % ("same account" if want else user), s["startup"] is not None and [e["id"] for e in s["startup"]] == want, s["startup"])
        app.cmd("set", key="interval", value=1000)
        app.close()


def explorer(app, pid):
    app.cmd("type", text="explorer")
    app.wait(lambda s: row(s, key="explorer.exe"))
    app.cmd("select_pid", pid=pid.value)
    app.click("EndTask")
    s = app.wait(lambda s: s["modal"])
    ok("End task on the desktop proposes to restart it", (s["modal"] or "").startswith("Explorer"), s["modal"])
    app.shot("explorer-dark")
    app.click("ModalOk")
    wrote = os.path.join(app.data, "explorer.txt")
    ok("its PID is the one restarted", until(lambda: os.path.exists(wrote)) and str(pid.value) in open(wrote).read())
    ok("the real one is still there", alive(pid.value))


def main():
    subprocess.run(["powershell", "-NoProfile", "-Command", "Add-Type -TypeDefinition $env:SRC -ReferencedAssemblies System.Windows.Forms,System.Drawing -OutputType WindowsApplication -OutputAssembly $env:OUT"],
                   env=dict(os.environ, SRC=SOURCE, OUT=DUMMY), check=True, timeout=120)
    dummy = subprocess.Popen([DUMMY])
    started.append(dummy)
    app = App()

    # ---- a window that does not answer ----
    app.cmd("type", text="PlumeTaskDummy")
    s = app.wait(lambda s: row(s, key="plumetaskdummy.exe"))
    r = row(s, key="plumetaskdummy.exe")
    ok("the program is listed, among those with a window", r.get("windowed") and not r.get("hung"), s["rows"])
    open(os.path.join(DIR, "hang"), "w").close()
    s = app.wait(lambda s: row(s, key="plumetaskdummy.exe").get("hung"), 25)
    ok("Not responding is said", row(s, key="plumetaskdummy.exe").get("hung"), s["rows"])
    ok("and it still counts as a program with a window", row(s, key="plumetaskdummy.exe").get("windowed"), s["rows"])
    ok("the sentence at the top names it", "dummy" in json.dumps(s["summary"]).lower(), s["summary"])
    app.shot("not-responding-dark")
    os.remove(os.path.join(DIR, "hang"))
    s = app.wait(lambda s: not row(s, key="plumetaskdummy.exe").get("hung", True), 25)
    ok("it answers again: nothing is said any more", not row(s, key="plumetaskdummy.exe").get("hung", True), s["rows"])

    # ---- End task, on that window only ----
    app.cmd("select_pid", pid=dummy.pid)
    app.click("EndTask")
    s = app.wait(lambda s: s["modal"])
    ok("End task asks first", "End" in (s["modal"] or "") and str(dummy.pid) in s["modal"] and alive(dummy.pid), s["modal"])
    app.click("ModalOk")
    ok("then ends it", until(lambda: not alive(dummy.pid)))

    end_task(app)

    # ---- Run new task ----
    app.cmd("type", text="")
    app.cmd("key", vk=0x4E, ctrl=True)
    ok("Ctrl+N opens Run new task", (app()["modal"] or "").startswith("Run"), app()["modal"])
    app.cmd("type", text="")
    app.click("ModalOk")
    ok("nothing typed: it stays open", (app()["modal"] or "").startswith("Run"))
    app.shot("run-dark")
    app.cmd("type", text='"%s" said "two words" 3' % DUMMY)
    app.click("ModalOk")
    said = os.path.join(DIR, "said.txt")
    ok("a program starts with its arguments", until(lambda: os.path.exists(said) and open(said).read().startswith("said|two words|3|")), os.path.exists(said) and open(said).read())
    ok("and the dialog closes", app.wait(lambda s: not s["modal"])["modal"] is None)
    app.click("RunTask")
    app.cmd("type", text=r"Z:\nothing\here.exe")
    app.click("ModalOk")
    s = app.wait(lambda s: s["toast"])
    ok("a program that does not exist is said, and can be corrected", s["toast"] and (s["modal"] or "").startswith("Run"), [s["toast"], s["modal"]])
    app.click("RunAdmin")
    app.cmd("type", text='"%s" said admin' % DUMMY)
    app.click("ModalOk")
    asked = os.path.join(app.data, "run.txt")
    ok("as administrator: Windows is asked (a test build writes it down)", until(lambda: os.path.exists(asked)) and "admin" in open(asked, encoding="utf-8").read())
    app.cmd("key", vk=0x1B)

    run_once(app)

    # ---- the desktop's own Explorer ----
    pid = ctypes.c_ulong()
    u32.GetShellWindow.restype = wt.HWND
    u32.GetWindowThreadProcessId(wt.HWND(u32.GetShellWindow()), ctypes.byref(pid))
    if pid.value:
        explorer(app, pid)

    # ---- the services of a host ----
    app.cmd("type", text="svchost")
    s = app.wait(lambda s: row(s, key="svchost.exe") or any("services" in str(r) for r in s["rows"]))
    if len(s["rows"]) < 6:
        i = next(i for i, r in enumerate(s["rows"]) if "group" in r)
        app.click("Chevron(%d)" % i)
    s = app.wait(lambda s: sum(1 for r in s["rows"] if r.get("services")) > 5)
    named = [r for r in s["rows"] if r.get("services")]
    ok("services are named under their host", len(named) > 5 and all(r["services"][0] in r["label"] for r in named), s["rows"][:5])
    app.shot("services-dark")

    # ---- performance: disks, and what the graphs cover ----
    app.cmd("go", page="perf")
    s = app.wait(lambda s: s["disks"] and s["disks"][0]["total"])
    ok("each disk has its free space", s["disks"] and all(0 < d["free"] < d["total"] for d in s["disks"] if d["total"]), s["disks"])
    real = shutil.disk_usage("C:\\")
    c = next((d for d in s["disks"] if "C:" in d["name"]), {})
    ok("the space of C: is Windows' own", c and abs(c["free"] - real.free) < 3 << 30 and c["total"] >= real.total, c)
    app.shot("perf-dark")
    for ms in (2000, 500):
        app.cmd("set", key="interval", value=ms)
        s = app.wait(lambda s: s["hist_ms"] == ms and s["hist_len"] >= 1)
        ok("the graphs say what they cover at %d ms" % ms, s["hist_ms"] == ms and s["hist_len"] < 20, [s["hist_ms"], s["hist_len"]])
    app.cmd("set", key="interval", value=1000)

    minimized(app)

    # ---- closed, opened again; the other looks ----
    app.cmd("set", key="desc", value=False)
    ok("it closes", app.close() == 0)
    for lang, theme in (("fr", "light"), ("de", "dark")):
        app = App(lang, theme)
        ok("settings are kept (%s)" % lang, app()["desc"] is False)
        app.cmd("go", page="apps")
        app.click("RunTask")
        app.cmd("type", text="notepad")
        app.shot("run-%s-%s" % (lang, theme))
        app.cmd("key", vk=0x1B)
        app.shot("apps-%s-%s" % (lang, theme))
        if pid.value:
            app.cmd("type", text="explorer")
            app.wait(lambda s: row(s, key="explorer.exe"))
            app.cmd("select_pid", pid=pid.value)
            app.click("EndTask")
            app.wait(lambda s: s["modal"])
            app.shot("explorer-%s-%s" % (lang, theme))
            app.click("ModalCancel")
        app.cmd("go", page="perf")
        time.sleep(3)
        app.shot("perf-%s-%s" % (lang, theme))
        app.close()
    opened_again()
    ok("nothing crashed", not os.path.exists(os.path.join(DIR, "crashes.log")))


try:
    main()
except Exception as e:  # noqa: BLE001
    import traceback
    ok("the test ran to its end", False, traceback.format_exc())
finally:
    for p in started:
        if p.poll() is None:
            subprocess.run(["taskkill", "/PID", str(p.pid), "/F"], capture_output=True)
            p.wait(10)
    for sub in (r"\Run", r"\StartupApproved\Run", r"\StartupApproved\Run32", r"\StartupApproved\StartupFolder", r"\StartupApproved", ""):
        try:
            winreg.DeleteKey(winreg.HKEY_CURRENT_USER, KEY + sub)
        except OSError:
            pass
    time.sleep(0.5)
    shutil.rmtree(DIR, ignore_errors=True)
print("%d ok, %d failed" % (good, len(bad)))
sys.exit(1 if bad else 0)
