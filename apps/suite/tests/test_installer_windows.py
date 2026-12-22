"""The questions PlumeSetup.exe asks a person, on the screen, in a throwaway profile.

    python apps/suite/tests/test_installer_windows.py <PlumeSetup.exe> <older> <newer> <folder for the pictures> [en]

The three installers carry real apps (Plume Notepad is opened, in the sandbox) and the same ones; the older and the
newer are built with PLUME_TEST_VERSION (1.9.5 and 2.0.5 around the version of the plume-suite.exe they carry). Everything happens under its own LOCALAPPDATA, with PLUME_SETUP_SANDBOX: no registry, no
shortcut, nothing of the real Plume. Its windows are pressed by messages, never with the mouse; only the programs of the
sandbox are closed. The installer's own windows do come to the front.
"""
import ctypes
import ctypes.wintypes as wt
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", "..", ".."))
SETUP, OLDER, NEWER, PICTURES = (os.path.abspath(a) for a in sys.argv[1:5])
LANG = sys.argv[5] if len(sys.argv) > 5 else "en"
WORK = os.path.join(tempfile.gettempdir(), "plume-installer-windows-%d" % os.getpid())
LOCAL, ROAMING = os.path.join(WORK, "local"), os.path.join(WORK, "roaming")
DIR = os.path.join(LOCAL, "Programs", "Plume")
SUITE = os.path.join(LOCAL, "Plume", "Suite")
RESULT = os.path.join(SUITE, "last-update.json")
ENV = {k: v for k, v in os.environ.items() if not k.upper().startswith("PLUME_")}
ENV.update(LOCALAPPDATA=LOCAL, APPDATA=ROAMING, PLUME_SETUP_SANDBOX="1", PLUME_SUITE_TEST_KEY="1", PLUME_SUITE_NOACTIVATE="1",
           PLUME_SUITE_DESKTOP=os.path.join(WORK, "desktop"), PLUME_DEFAULTS_ROOT=r"Software\PlumeInstallerWindowsTest")
fails, passed = [], []
u32, k32, psapi = ctypes.WinDLL("user32"), ctypes.WinDLL("kernel32"), ctypes.WinDLL("psapi")
k32.OpenProcess.restype = wt.HANDLE
u32.SendMessageTimeoutW.argtypes = [wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM, wt.UINT, wt.UINT, ctypes.c_void_p]
CALLBACK = ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)
YES, OTHER, CLOSE = 100, 101, 2  # the installer's buttons, in their order; the cross (and OK, when it is alone)


def check(label, ok, extra=""):
    print(("PASS " if ok else "FAIL ") + label + ("" if ok else "   " + str(extra)[:800]), flush=True)
    (passed if ok else fails).append(label)


def processes():
    arr, got, out = (wt.DWORD * 8192)(), wt.DWORD(), []
    psapi.EnumProcesses(arr, ctypes.sizeof(arr), ctypes.byref(got))
    for pid in arr[: got.value // 4]:
        h = k32.OpenProcess(0x1000, False, pid)
        if h:
            buf, size = ctypes.create_unicode_buffer(1024), wt.DWORD(1024)
            if k32.QueryFullProcessImageNameW(h, 0, buf, ctypes.byref(size)) and os.path.normcase(buf.value).startswith(os.path.normcase(WORK) + os.sep):
                out.append((pid, os.path.basename(buf.value).lower()))
            k32.CloseHandle(h)
    return out


def running(name):
    return [pid for pid, n in processes() if n.rsplit(".", 1)[0] == name]


def windows(pid):
    out = []

    def each(h, _):
        p, c = wt.DWORD(), ctypes.create_unicode_buffer(64)
        u32.GetWindowThreadProcessId(h, ctypes.byref(p))
        if p.value == pid and u32.IsWindowVisible(h):
            u32.GetClassNameW(h, c, 64)
            out.append((h, c.value))
        return True

    u32.EnumWindows(CALLBACK(each), 0)
    return out


def buttons(h):
    out = []

    def each(b, _):
        c, t = ctypes.create_unicode_buffer(64), ctypes.create_unicode_buffer(200)
        u32.GetClassNameW(b, c, 64)
        if c.value == "Button" and u32.IsWindowVisible(b):
            u32.GetWindowTextW(b, t, 200)
            out.append(t.value)
        return True

    u32.EnumChildWindows(h, CALLBACK(each), 0)
    return out


def question(p, timeout=60, other_than=None):
    """The window the installer shows now (None: it ended without one)."""
    end = time.time() + timeout
    while time.time() < end:
        for h, c in windows(p.pid):
            if c == "#32770" and h != other_than:
                time.sleep(0.6)
                return h
        if p.poll() is not None:
            return None
        time.sleep(0.1)
    raise RuntimeError("the installer shows nothing and does not end")


def picture(p, name):
    time.sleep(0.6)  # (the window is there before it is painted)
    capture = os.path.join(ROOT, "apps", "fex", "tests", "ui", "capture.ps1")
    subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", capture, "-ProcId", str(p.pid), "-Out", os.path.join(PICTURES, name)],
                   capture_output=True)


def press(h, button):
    u32.SendMessageTimeoutW(h, 0x466 if button >= 100 else 0x111, button, 0, 2, 5000, None)  # TDM_CLICK_BUTTON, WM_COMMAND


def start(exe, *args):
    return subprocess.Popen([exe, *args], env=ENV, cwd=WORK)


def app(name):
    si = subprocess.STARTUPINFO()
    si.dwFlags, si.wShowWindow = 1, 4
    p = subprocess.Popen([os.path.join(DIR, name + ".exe")], env=ENV, cwd=DIR, startupinfo=si)
    end = time.time() + 30
    while time.time() < end and not windows(p.pid):
        time.sleep(0.2)
    time.sleep(1)
    return p


def close_all():
    for pid, _ in processes():
        subprocess.run(["taskkill", "/PID", str(pid)], capture_output=True)
    time.sleep(2)
    for pid, _ in processes():
        subprocess.run(["taskkill", "/F", "/PID", str(pid)], capture_output=True)
    time.sleep(0.5)


def result():
    with open(RESULT, encoding="utf-8") as f:
        r = json.load(f)
    return r, {a["key"]: a["state"] for a in r["apps"]}


def data(rel):
    with open(os.path.join(DIR, rel), "rb") as f:
        return f.read()


def main():
    # 1. the older installer first: nothing to ask on a new PC
    check("a silent first installation", subprocess.run([OLDER, "--quiet"], env=ENV, timeout=300).returncode == 0)
    for a in ("notepad", "convert"):
        check("--install " + a, subprocess.run([OLDER, "--install", a], env=ENV, timeout=300).returncode == 0)
    real = data("plume-convert.exe")

    # 2. the newer one, an app open: it is closed when the person says so, and the result is written for Plume Suite.
    # (both installers carry the same programs here: the file is changed so that there is something to write)
    note = app("plume-notepad")
    whole = data("plume-notepad.exe")
    check("Plume Notepad is open in the sandbox", bool(windows(note.pid)))
    os.rename(os.path.join(DIR, "plume-notepad.exe"), os.path.join(DIR, "plume-notepad.old"))
    with open(os.path.join(DIR, "plume-notepad.exe"), "wb") as f:
        f.write(whole + b" ")
    p = start(SETUP)
    h = question(p)
    check("it asks about the open app, with two answers", h and len([b for b in buttons(h) if b]) == 2, h and buttons(h))
    picture(p, "open-%s.png" % LANG)
    press(h, YES)
    p.wait(120)
    check("the app was closed", note.poll() is not None)
    check("the installation is done", p.returncode == 0 and data("plume-notepad.exe") == whole, p.returncode)
    r, states = result()
    check("the result says what was written", r["finished"] and states.get("notepad") == "updated" and states.get("convert") == "same", r)
    end = time.time() + 20
    while time.time() < end and not running("plume-suite"):
        time.sleep(0.3)
    check("Plume Suite opens", bool(running("plume-suite")))
    close_all()

    # 3. the same version again: Repair or open; Repair puts a damaged program back and says which
    with open(os.path.join(DIR, "plume-convert.exe"), "wb") as f:
        f.write(real[: len(real) // 2])
    p = start(SETUP)
    h = question(p)
    check("the same version: two answers", h and len([b for b in buttons(h) if b]) == 2, h and buttons(h))
    picture(p, "same-%s.png" % LANG)
    press(h, YES)
    after = question(p, 120, h)
    check("it says what was repaired", after is not None and data("plume-convert.exe") == real)
    picture(p, "repaired-%s.png" % LANG)
    press(after, CLOSE)
    p.wait(60)
    time.sleep(2)
    close_all()
    p = start(SETUP)
    press(question(p), CLOSE)
    p.wait(60)
    check("closed by its cross: nothing done, nothing opened", p.returncode == 1 and not processes(), (p.returncode, processes()))

    # 4. an older installer: refused unless the person insists
    before = {n: data(n) for n in os.listdir(DIR) if n.endswith(".exe")}
    p = start(OLDER)
    h = question(p)
    picture(p, "older-%s.png" % LANG)
    press(h, OTHER)
    p.wait(60)
    check("an older version: Cancel leaves everything", p.returncode == 1 and before == {n: data(n) for n in before}, p.returncode)

    # 5. an app that is open and stays open: nothing is lost, the new version waits
    note = app("plume-notepad")
    os.rename(os.path.join(DIR, "plume-notepad.exe"), os.path.join(DIR, "plume-notepad.old"))
    with open(os.path.join(DIR, "plume-notepad.exe"), "wb") as f:
        f.write(whole + b" ")
    p = start(SETUP)
    press(question(p), OTHER)
    p.wait(60)
    check("the same version, Open Plume Suite: nothing written", data("plume-notepad.exe") == whole + b" ")
    p = start(NEWER)
    press(question(p), OTHER)
    after = question(p, 120)
    check("left open: it goes on", note.poll() is None and data("plume-notepad.exe") == whole)
    if after:
        picture(p, "left-open-%s.png" % LANG)
        press(after, CLOSE)
    p.wait(60)
    check("nothing failed", p.returncode == 0, p.returncode)
    time.sleep(2)
    close_all()

    # 6. two installers at once: the second one waits, or says so
    held = start(OLDER)
    h = question(held)
    t = time.time()
    p = start(SETUP)
    w = question(p, 30)
    check("a second installer says that another one is running", w is not None and time.time() - t > 8, time.time() - t)
    picture(p, "running-%s.png" % LANG)
    press(w, CLOSE)
    p.wait(20)
    check("and ends with its own code", p.returncode == 7, p.returncode)
    press(h, OTHER)
    held.wait(20)


os.makedirs(WORK)
os.makedirs(ROAMING)
os.makedirs(PICTURES, exist_ok=True)
os.makedirs(SUITE)
with open(os.path.join(SUITE, "settings.json"), "w", encoding="utf-8") as f:
    f.write(json.dumps({"lang": LANG, "welcome": "update"}, separators=(",", ":")))
try:
    main()
finally:
    close_all()
    for _ in range(10):
        shutil.rmtree(WORK, ignore_errors=True)
        if not os.path.exists(WORK):
            break
        time.sleep(1)
    subprocess.run(["reg", "delete", r"HKCU\Software\PlumeInstallerWindowsTest", "/f"], capture_output=True)
print("%d passed, %d failed" % (len(passed), len(fails)))
sys.exit(1 if fails else 0)
