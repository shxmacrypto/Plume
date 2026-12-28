"""Updates of the whole suite, in a throwaway profile: from the published 1.9.0, cut in the middle, and by itself.

    python apps/suite/tests/test_update_chain.py <published 1.9.0 PlumeSetup.exe> <PlumeSetup.exe> <newer PlumeSetup.exe> [pictures folder]

The two new installers carry a Plume Suite built with --features test-hook; the newer one is built with
PLUME_TEST_VERSION set to a later version, and its plume-suite.exe and plume-convert.exe have one more byte at their end, so that they are
other files. A local server plays GitHub (PLUME_UPDATE_FEED); its apps.json also names an app that no version knows.
Own LOCALAPPDATA and APPDATA, PLUME_SETUP_SANDBOX, PLUME_SUITE_TEST_KEY: nothing of the real Plume is read or written.
Only the programs of the sandbox are closed, by PID.
"""
import ctypes
import ctypes.wintypes as wt
import hashlib
import http.server
import json
import os
import random
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time

sys.stdout.reconfigure(encoding="utf-8", errors="replace")
ROOT = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", ".."))
PUBLISHED, A, B = (os.path.abspath(a) for a in sys.argv[1:4])
PICTURES = os.path.abspath(sys.argv[4]) if len(sys.argv) > 4 else None
PUBLISHED_SHA = "d26d64e036ceb3c7f55812327c59e0132d326d54e8633ff649f90df86e56ca38"
FEED_PORT, HOOK = 9427, 9428
FEED = "http://127.0.0.1:%d" % FEED_PORT
WORK = os.path.join(tempfile.gettempdir(), "plume-update-chain-%d" % os.getpid())
LOCAL, ROAMING, TMP = (os.path.join(WORK, n) for n in ("local", "roaming", "temp"))
DIR = os.path.join(LOCAL, "Programs", "Plume")
DATA = os.path.join(LOCAL, "Plume", "Suite")
RESULT = os.path.join(DATA, "last-update.json")
SETUP, SUITE, CONVERT, NOTEPAD = (os.path.join(DIR, n) for n in ("PlumeSetup.exe", "plume-suite.exe", "plume-convert.exe", "plume-notepad.exe"))
DEFAULTS = r"Software\PlumeUpdateChainTest"
ENV = {k: v for k, v in os.environ.items() if not k.upper().startswith("PLUME_")}
ENV.update(LOCALAPPDATA=LOCAL, APPDATA=ROAMING, TEMP=TMP, TMP=TMP, PLUME_SETUP_SANDBOX="1", PLUME_SUITE_TEST_KEY="1", PLUME_SUITE_NOACTIVATE="1",
           PLUME_SUITE_STALE="1", PLUME_SUITE_DESKTOP=os.path.join(WORK, "desktop"), PLUME_DEFAULTS_ROOT=DEFAULTS, PLUME_SUITE_TEST_PORT=str(HOOK),
           PLUME_UPDATE_FEED=FEED + "/latest.json",
           # (what the person does meanwhile, a full screen or a locked session, changes nothing here)
           PLUME_SUITE_FAKE_BUSY=os.path.join(WORK, "busy"), PLUME_SUITE_FAKE_METERED="0")
fails, passed, asked, published = [], [], [], {}
k32, psapi = ctypes.WinDLL("kernel32", use_last_error=True), ctypes.WinDLL("psapi")
k32.OpenProcess.restype = k32.CreateFileW.restype = wt.HANDLE


def check(label, ok, extra=""):
    print(("PASS " if ok else "FAIL ") + label + ("" if ok else "   " + str(extra)[:1500]), flush=True)
    (passed if ok else fails).append(label)


def sha(p):
    with open(p, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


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


def close_all():
    for pid, _ in processes():
        subprocess.run(["taskkill", "/PID", str(pid)], capture_output=True)
    end = time.time() + 6
    while time.time() < end and processes():
        time.sleep(0.3)
    for pid, _ in processes():
        subprocess.run(["taskkill", "/F", "/PID", str(pid)], capture_output=True)
    time.sleep(0.5)


class Feed(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def answer(self, code, body=b"", headers=()):
        self.send_response(code)
        for k, v in headers:
            self.send_header(k, v)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Connection", "close")
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)

    def do_GET(self):
        asked.append(self.path)
        tag, body = published["tag"], published["bytes"]
        dl = "/releases/download/%s/" % tag
        if self.path == "/releases/latest":
            return self.answer(302, headers=[("Location", "/releases/tag/" + tag)])
        if self.path.startswith("/releases/tag/"):
            return self.answer(200, b"release page")
        if self.path == "/latest.json":
            asset = {"name": "PlumeSetup.exe", "browser_download_url": FEED + dl + "PlumeSetup.exe", "size": len(body), "digest": "sha256:" + published.get("sha", hashlib.sha256(body).hexdigest())}
            more = {"name": "apps.json", "browser_download_url": FEED + dl + "apps.json", "size": len(published["apps"]), "digest": None}
            return self.answer(200, json.dumps({"tag_name": tag, "html_url": FEED + "/releases/tag/" + tag, "assets": [more, asset]}).encode())
        if self.path == dl + "PlumeSetup.exe":
            return self.answer(200, body)
        if self.path == dl + "apps.json":
            return self.answer(200, published["apps"])
        return self.answer(404, b"not here")

    do_HEAD = do_GET


def listing(setup):
    j = json.loads(subprocess.run([setup, "--list"], cwd=os.path.dirname(setup), capture_output=True, timeout=120).stdout)
    return j["version"], {f["name"]: f for f in j["files"]}


def publish(setup):
    """The release made of that installer: its apps.json as release.ps1 writes it, plus an app of a later time."""
    version, files = listing(setup)
    apps = {("web" if n == "plume.exe" else n[6:-4]): dict(version=f["version"], exe=n, size=f["size"], sha256=f["sha256"])
            for n, f in files.items() if n.endswith(".exe") and n != "plume-suite.exe"}
    apps = {"a-later-app": dict(version="1.0.0", exe="plume-a-later-app.exe", size=5, sha256="0" * 64, needs=["web"]), **apps}
    published.clear()
    published.update(tag="v" + version, bytes=open(setup, "rb").read(), apps=json.dumps({"format": 1, "suite": version, "apps": apps}).encode())
    asked.clear()
    return version, files


def hook(cmd, timeout=40):
    end = time.time() + timeout
    while True:
        try:
            with socket.create_connection(("127.0.0.1", HOOK), timeout=5) as s:
                s.settimeout(timeout)
                s.sendall((json.dumps(cmd) + "\n").encode())
                buf = b""
                while not buf.endswith(b"\n"):
                    part = s.recv(1 << 20)
                    if not part:
                        break
                    buf += part
                return json.loads(buf)
        except (OSError, ValueError):
            if time.time() > end:
                raise
            time.sleep(0.4)


def until(what, timeout=90):
    end, v = time.time() + timeout, None
    while time.time() < end:
        try:
            v = what()
            if v:
                return v
        except Exception:
            pass
        time.sleep(0.3)
    return v


def held(path):
    """The file read by another program that lets nobody replace it (an antivirus, a backup)."""
    h = k32.CreateFileW(path, 0x80000000, 1, None, 3, 0, None)
    assert h and h != wt.HANDLE(-1).value, ctypes.get_last_error()
    return h


def hub(*args, **env):
    return subprocess.Popen([SUITE, *args], env={**ENV, **env}, cwd=DIR)


def picture(name):
    if PICTURES:
        pid = [p for p, n in processes() if n == "plume-suite.exe"][0]
        capture = os.path.join(ROOT, "apps", "fex", "tests", "ui", "capture.ps1")
        subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", capture, "-ProcId", str(pid), "-Out", os.path.join(PICTURES, name + ".png")], capture_output=True)


def settings(**more):
    with open(os.path.join(DATA, "settings.json"), "w", encoding="utf-8") as f:
        f.write(json.dumps({"lang": "en", "welcome": "update", **more}, separators=(",", ":")))


def programs():
    return {n: sha(os.path.join(DIR, n)) for n in os.listdir(DIR) if n.endswith(".exe") and not n.startswith("PlumeSetup")}


def main():
    check("the published 1.9.0 installer, as GitHub serves it", sha(PUBLISHED) == PUBLISHED_SHA)
    _, in_a = listing(A)
    newer, in_b = listing(B)

    print("-- 1.9.0 to 2.0.0, by the 1.9.0 Plume Suite, one file held by another program", flush=True)
    check("1.9.0 installs", subprocess.run([PUBLISHED, "--quiet"], env=ENV, timeout=300).returncode == 0)
    for a in ("notepad", "convert", "drop"):
        check("1.9.0 installs " + a, subprocess.run([SETUP, "--install", a], env=ENV, timeout=300).returncode == 0)
    settings()
    old = programs()
    publish(A)
    h = held(CONVERT)
    before = hub("--update-now")
    new = until(lambda: before.poll() is not None and sha(SUITE) == in_a["plume-suite.exe"]["sha256"] and hook({"cmd": "state"}, 3), 240)
    check("the 1.9.0 Plume Suite updates itself and the new one opens", bool(new), (asked, processes()))
    check("it never asked for apps.json: an app it does not know changes nothing", not [p for p in asked if p.endswith("apps.json")], asked)
    o = hook({"cmd": "outcome"})
    check("the new one says which app kept its version, and why", o and o["finished"] and o["left"] == ["convert"] and "another program" in o["failed"], o)
    check("its first page does not say that everything is up to date", o and o["heading"].startswith("Not updated: Convert"), o)
    now = programs()
    check("that app still is the 1.9.0 one, whole", now["plume-convert.exe"] == old["plume-convert.exe"])
    check("the others are the new ones", all(now[n] == in_a[n]["sha256"] for n in now if n != "plume-convert.exe"), now)
    check("no app was added (Plume Snap, the unknown one)", sorted(now) == sorted(old), sorted(now))
    time.sleep(1.5)
    picture("kept-en")
    k32.CloseHandle(wt.HANDLE(h))
    hook({"cmd": "outcome", "act": "finish"})
    o = until(lambda: (lambda x: x if x and not x["finishing"] and not x["left"] else None)(hook({"cmd": "outcome"})))
    check("Try again: the kept installer writes it, without a download", sha(CONVERT) == in_a["plume-convert.exe"]["sha256"] and o and "Convert" in o["updated"], o)
    check("one download in all", len([p for p in asked if p.endswith("PlumeSetup.exe")]) == 1, asked)
    time.sleep(1.5)
    picture("updated-en")
    hook({"cmd": "outcome", "act": "close"})
    check("closed: nothing more to say", hook({"cmd": "outcome"}) is None and not os.path.exists(RESULT))
    close_all()

    print("-- an update cut anywhere", flush=True)
    sides = {n: {in_a[n]["sha256"], in_b[n]["sha256"]} for n in programs()}
    random.seed(7)
    cut, seen = 0, set()
    for i in range(14):
        # back to the version before, then the newer one stopped at another moment each time
        subprocess.run([A, "--repair", "suite", "notepad", "convert", "drop"], env=ENV, timeout=120)
        shutil.copyfile(A, SETUP)
        p = subprocess.Popen([B, "--update"], env=ENV)
        time.sleep(0.05 + 0.16 * i + random.random() * 0.1)
        if p.poll() is None:
            p.kill()
            cut += 1
        p.wait()
        bad = [n for n, s in sides.items() if not os.path.isfile(os.path.join(DIR, n)) or sha(os.path.join(DIR, n)) not in s]
        if bad:
            check("cut %d: every program is there, the one before or the new one" % i, False, bad)
        seen.add(sum(1 for n, s in programs().items() if s == in_b[n]["sha256"]))
        code = subprocess.run([B, "--update"], env=ENV, timeout=120).returncode
        if code or any(s != in_b[n]["sha256"] for n, s in programs().items()):
            check("cut %d: the next update ends it" % i, False, code)
        left = [n for n in os.listdir(DIR) if n.endswith(".new")]
        if left:
            check("cut %d: nothing half written is left" % i, False, left)
    check("%d updates stopped in the middle (%s programs new at that moment): always a working program, and the next one ends it" % (cut, sorted(seen)), cut >= 5)

    # the PC went off after Plume Suite and before the apps: the new Plume Suite says it, and ends it
    subprocess.run([A, "--repair", "convert", "drop"], env=ENV, timeout=120)
    with open(RESULT, "w") as f:
        json.dump({"format": 1, "version": newer, "finished": False, "time": 5, "plan": ["suite", "notepad", "convert", "drop"], "apps": []}, f)
    os.rename(NOTEPAD, os.path.join(DIR, "plume-notepad.old"))  # (and between the two steps of an open app)
    shutil.copyfile(os.path.join(DIR, "plume-notepad.old"), os.path.join(DIR, "plume-notepad.new"))
    hub()
    o = until(lambda: hook({"cmd": "outcome"}))
    check("opened after a cut: it says so", o and not o["finished"] and o["left"] == ["notepad", "convert", "drop"], o)
    check("the program that was missing is back at once", until(lambda: os.path.isfile(NOTEPAD), 10) and sha(NOTEPAD) == in_b["plume-notepad.exe"]["sha256"])
    time.sleep(1.5)
    picture("cut-en")
    asked.clear()
    hook({"cmd": "outcome", "act": "finish"})
    until(lambda: (lambda x: x is None or (x["finished"] and not x["finishing"]))(hook({"cmd": "outcome"})))
    check("Finish: everything is the new version, nothing downloaded", all(s == in_b[n]["sha256"] for n, s in programs().items()) and not [p for p in asked if "download" in p], (programs(), asked))
    close_all()

    print("-- by itself, at the start with Windows", flush=True)
    quick = dict(PLUME_SUITE_STARTUP_DELAY="200", PLUME_SUITE_STARTUP_LIMIT="6000", PLUME_SUITE_STARTUP_POLL="400")

    def back_to_a():
        subprocess.run([A, "--repair", "suite", "notepad", "convert", "drop"], env=ENV, timeout=120)
        shutil.copyfile(A, SETUP)
        subprocess.run([SUITE, "--register"], env=ENV, timeout=60)

    back_to_a()
    publish(B)
    at_a = programs()
    settings(auto_update=True)
    note = subprocess.Popen([NOTEPAD], env=ENV, cwd=DIR)
    time.sleep(4)
    p = hub("--startup", **quick)
    time.sleep(12)
    check("never while a Plume app is open", programs() == at_a, processes())
    close_all()
    published["sha"] = "0" * 64
    p = hub("--startup", **quick)
    until(lambda: [x for x in asked if x.endswith("PlumeSetup.exe")], 30)
    time.sleep(4)
    check("never a download whose SHA-256 is not the published one", programs() == at_a and p.poll() != 9, p.poll())
    close_all()
    del published["sha"]
    p = hub("--startup", **quick)
    try:
        p.wait(120)
    except subprocess.TimeoutExpired:
        pass
    check("asked for: installed, no window (exit code 9)", p.returncode == 9 and all(s == in_b[n]["sha256"] for n, s in programs().items()), (p.returncode, asked, processes()))
    copies = os.path.join(DATA, "backups")
    made = os.listdir(copies) if os.path.isdir(copies) else []
    check("and the weekly copy of the settings was made", len(made) == 1 and made[0].startswith("Settings ") and made[0].endswith(".plumepack"), made)
    close_all()
    back_to_a()
    settings()
    asked.clear()
    p = hub("--startup", **quick)
    until(lambda: [x for x in asked if x.endswith("/releases/latest")], 30)
    time.sleep(6)
    check("not asked for: nothing is installed, nothing downloaded", programs() == at_a and not [x for x in asked if x.endswith("PlumeSetup.exe")], asked)
    close_all()


for d in (DATA, ROAMING, TMP):
    os.makedirs(d)
if PICTURES:
    os.makedirs(PICTURES, exist_ok=True)
server = http.server.ThreadingHTTPServer(("127.0.0.1", FEED_PORT), Feed)
threading.Thread(target=server.serve_forever, daemon=True).start()
try:
    main()
except Exception as e:
    import traceback
    traceback.print_exc()
    check("the test ran to its end", False, repr(e))
finally:
    server.shutdown()
    close_all()
    for _ in range(10):
        shutil.rmtree(WORK, ignore_errors=True)
        if not os.path.exists(WORK):
            break
        time.sleep(1)
    for k in (DEFAULTS, r"Software\PlumeSuiteTest", r"Software\Microsoft\Windows\CurrentVersion\Uninstall\PlumeSuiteTest"):
        subprocess.run(["reg", "delete", "HKCU\\" + k, "/f"], capture_output=True)
print("%d passed, %d failed" % (len(passed), len(fails)))
sys.exit(1 if fails else 0)
