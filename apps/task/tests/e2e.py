"""Plume Task on screen, on programs of its own: a test-hook build is driven by its socket.

    python apps/task/tests/e2e.py <plume-task.exe built with --features test-hook> [folder for the pictures]

It starts a small window made here (PlumeTaskDummy.exe) that stops answering when asked, and ends only that one, by its
PID. The Explorer of this PC is never ended: a test build writes what it would do in explorer.txt. The startup page
reads a key of the test. Port 9531. Its files are in %TEMP%\\plume-next\\task and go away at the end."""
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
    if (a.Length > 0 && a[0] == "said") { File.WriteAllText(Path.Combine(dir, "said.txt"), string.Join("|", a) + "|" + Environment.CurrentDirectory); return; }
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
    def __init__(self, lang="en", theme="dark"):
        self.data = os.path.join(DIR, "data")
        os.makedirs(os.path.join(DIR, "startup"), exist_ok=True)
        env = dict(os.environ, PLUME_TASK_TEST_PORT=str(PORT), PLUME_TASK_NOACTIVATE="1", PLUME_TASK_DIR=self.data, PLUME_TASK_STARTUP_KEY=KEY,
                   PLUME_TASK_STARTUP_DIR=os.path.join(DIR, "startup"), PLUME_SUITE_LANG=lang, PLUME_SUITE_THEME=theme, PLUME_CRASH_LOG=os.path.join(DIR, "crashes.log"))
        self.p = subprocess.Popen([EXE], env=env)
        started.append(self.p)

        def link():
            try:
                return socket.create_connection(("127.0.0.1", PORT), timeout=40)
            except OSError:
                return None
        self.f = until(link, 30).makefile("rw", encoding="utf-8", newline="\n")
        until(lambda: self()["samples"] >= 2)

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

    # ---- the desktop's own Explorer ----
    pid = ctypes.c_ulong()
    u32.GetWindowThreadProcessId(wt.HWND(u32.GetShellWindow()), ctypes.byref(pid))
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
