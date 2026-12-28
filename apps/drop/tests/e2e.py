# -*- coding: utf-8 -*-
"""Plume Drop end to end: a phone lets itself in, its connection is cut in the middle of a file, the window says it waits,
the phone goes on from there; a question comes while a text is being written; pictures leave the memory with their lines;
the folder for received files cannot be opened; the window closes in the middle of a file. The phone is this script.

    cargo build --profile fast -p plume-drop --features test-hook
    python apps/drop/tests/e2e.py <plume-drop.exe> [--port 47791] [--shots <folder>] [--lang en] [--theme dark]

Everything in a temporary folder, on 127.0.0.1 only (no firewall question), no focus."""
import ctypes, ctypes.wintypes as wt, http.client, json, os, shutil, socket, struct, subprocess, sys, tempfile, time, zlib

sys.stdout.reconfigure(encoding="utf-8")


def arg(name, default=None):
    return sys.argv[sys.argv.index(name) + 1] if name in sys.argv else default


EXE, PORT, SHOTS = os.path.abspath(sys.argv[1]), int(arg("--port", "47791")), arg("--shots")
HUB, TOKEN = PORT + 1, "ABCDEFGHJKLMNPQRSTUVWXYZ23456789"
LANG, THEME = arg("--lang", "en"), arg("--theme", "dark")
ROOT = tempfile.mkdtemp(prefix="plume-drop-e2e-")
u32, g32 = ctypes.windll.user32, ctypes.windll.gdi32
u32.GetDC.restype = g32.CreateCompatibleDC.restype = g32.CreateCompatibleBitmap.restype = ctypes.c_void_p
u32.GetDC.argtypes = [ctypes.c_void_p]
u32.ReleaseDC.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
u32.PrintWindow.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_uint]
g32.CreateCompatibleDC.argtypes = g32.DeleteDC.argtypes = g32.DeleteObject.argtypes = [ctypes.c_void_p]
g32.CreateCompatibleBitmap.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_int]
g32.SelectObject.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
g32.GetDIBits.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_uint, ctypes.c_uint, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_uint]
passed, failed = 0, []


def check(label, ok, found=""):
    global passed
    if ok:
        passed += 1
        print("PASS " + label, flush=True)
    else:
        failed.append(label)
        print("FAIL %s   %s" % (label, found), flush=True)


class App:
    def __init__(self):
        env = {k: v for k, v in os.environ.items() if not k.startswith("PLUME_")}
        env.update(LOCALAPPDATA=os.path.join(ROOT, "local"), APPDATA=os.path.join(ROOT, "roaming"), PLUME_DROP_DIR=os.path.join(ROOT, "data"),
                   PLUME_DROP_NOACTIVATE="1", PLUME_DROP_TEST_PORT=str(PORT), PLUME_DROP_BIND="127.0.0.1", PLUME_DROP_PORT=str(HUB), PLUME_DROP_TOKEN=TOKEN, PLUME_SUITE_LANG=LANG, PLUME_SUITE_THEME=THEME)
        self.p = subprocess.Popen([EXE], env=env)
        for _ in range(150):
            try:
                self.s = socket.create_connection(("127.0.0.1", PORT), timeout=60)
                break
            except OSError:
                time.sleep(0.1)
        self.f = self.s.makefile("rw", encoding="utf-8", newline="\n")

    def k(self, cmd, **more):
        self.f.write(json.dumps({"cmd": cmd, **more}) + "\n")
        self.f.flush()
        return json.loads(self.f.readline())

    def wait(self, test, secs=15):
        end = time.time() + secs
        while True:
            st = self.k("state")
            if test(st) or time.time() > end:
                return st
            time.sleep(0.05)

    def shot(self, name):
        if not SHOTS:
            return
        from PIL import Image
        os.makedirs(SHOTS, exist_ok=True)
        time.sleep(0.9)
        h, r = ctypes.c_void_p(self.k("state")["hwnd"]), wt.RECT()
        u32.GetWindowRect(h, ctypes.byref(r))
        w, hh = r.right - r.left, r.bottom - r.top
        dc = u32.GetDC(h)
        mem, bmp = g32.CreateCompatibleDC(dc), g32.CreateCompatibleBitmap(dc, w, hh)
        g32.SelectObject(mem, bmp)
        u32.PrintWindow(h, mem, 2)
        buf = ctypes.create_string_buffer(w * hh * 4)
        n = lambda v, k: v.to_bytes(k, "little", signed=True)
        head = ctypes.create_string_buffer(n(40, 4) + n(w, 4) + n(-hh, 4) + n(1, 2) + n(32, 2) + bytes(24))
        g32.GetDIBits(mem, bmp, 0, hh, buf, head, 0)
        Image.frombuffer("RGBA", (w, hh), buf, "raw", "BGRA", 0, 1).convert("RGB").save(os.path.join(SHOTS, "%s-%s-%s.png" % (name, THEME, LANG)))
        g32.DeleteObject(bmp)
        g32.DeleteDC(mem)
        u32.ReleaseDC(h, dc)

    def close(self):
        self.k("quit")
        try:
            self.p.wait(10)
        except subprocess.TimeoutExpired:
            self.p.kill()


DEVICE = "phoneOfTheTest0123456789"
key = ""


def ask(port, method, path, body=b"", ranges=None):
    c = http.client.HTTPConnection("127.0.0.1", port, timeout=20)
    head = {"X-Drop-Token": TOKEN, "X-Drop-Device": DEVICE, "X-Drop-Key": key}
    c.request(method, path, body, {**head, **({"Range": ranges} if ranges else {})})
    r = c.getresponse()
    data = r.read()
    c.close()
    return r.status, data


def part(port, name, up, at, data, stop):
    """Sends `data` from `at`; stops after `stop` bytes, the connection left open."""
    s = socket.create_connection(("127.0.0.1", port), timeout=20)
    s.sendall(("POST /api/upload?name=%s&up=%s&at=%d&size=%d HTTP/1.1\r\nHost: x\r\nContent-Length: %d\r\nX-Drop-Token: %s\r\nX-Drop-Device: %s\r\nX-Drop-Key: %s\r\n\r\n"
               % (name, up, at, len(data), len(data) - at, TOKEN, DEVICE, key)).encode())
    s.sendall(data[at:at + stop])
    return s


def png(shade):
    """A picture of 300 x 200 pixels, of one colour."""
    piece = lambda kind, data: struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    rows = (b"\0" + bytes([shade, 80, 160]) * 300) * 200
    return b"\x89PNG\r\n\x1a\n" + piece(b"IHDR", struct.pack(">IIBBBBB", 300, 200, 8, 2, 0, 0, 0)) + piece(b"IDAT", zlib.compress(rows)) + piece(b"IEND", b"")


a = None
try:
    a = App()
    st = a.wait(lambda s: s["port"])
    port, inbox = st["port"], os.path.join(ROOT, "in")
    os.makedirs(inbox)
    a.k("set", key="folder", value=inbox)
    a.k("set", key="ip", value="192.168.1.20")
    code, body = ask(port, "POST", "/api/hello", json.dumps({"name": "Pixel 8"}).encode())
    check("the phone asks to come in", code == 200 and json.loads(body)["status"] == "pending", body)
    a.wait(lambda s: s["asks"])
    a.k("click", id="Allow")
    a.wait(lambda s: not s["asks"])
    code, body = ask(port, "GET", "/api/poll?since=0")
    key = json.loads(body).get("key", "")
    check("the PC lets it in", json.loads(body)["status"] == "allowed" and key, body)

    film = os.urandom(1 << 20) * 24
    up = "0123456789abcdef0123456789abcdef"
    s = part(port, "holiday.mp4", up, 0, film, 10 << 20)
    st = a.wait(lambda s: s["history"] and s["awake"])
    check("while it arrives, the PC stays awake", st["awake"] and st["history"][0]["state"].startswith("Running"), st["history"][:1])
    a.shot("receiving")
    s.close()
    st = a.wait(lambda s: s["waiting"] == 1)
    check("cut half way: the window says it waits, the PC may sleep", st["waiting"] == 1 and not a.wait(lambda s: not s["awake"])["awake"], st["log"][-3:])
    a.shot("waiting")
    code, body = ask(port, "GET", "/api/upload?up=" + up)
    at = json.loads(body).get("at", -1)
    check("the phone is told where it stopped", 0 < at <= 10 << 20, body)
    check("no half file under its own name", "holiday.mp4" not in os.listdir(inbox), os.listdir(inbox))
    s = part(port, "holiday.mp4", up, at, film, len(film))
    answer = s.recv(65536)
    s.close()
    st = a.wait(lambda s: s["waiting"] == 0 and "Done" in s["history"][0]["state"])
    whole = os.path.join(inbox, "holiday.mp4")
    check("it goes on from there, and the file is whole", b" 200 " in answer[:20] and open(whole, "rb").read() == film and len(os.listdir(inbox)) == 1, (answer[:80], os.listdir(inbox)))
    check("one line for it in the list", len(st["history"]) == 1, st["history"])

    # the PC's files, resumed by the phone's browser
    a.k("share", paths=[whole])
    st = a.wait(lambda s: len(s["history"]) == 2)
    offer = next(h for h in st["history"] if "Out" in h["dir"] or h["path"] and h["id"] != st["history"][-1]["id"])
    code, body = ask(port, "GET", "/api/file/%d" % offer["id"], ranges="bytes=1000000-1000099")
    check("a part of a file of the PC", code == 206 and body == film[1000000:1000100], (code, len(body)))

    # a text is being written when another device asks: the question can be read, and answered with Esc; the text stays
    def someone(device):
        c = http.client.HTTPConnection("127.0.0.1", port, timeout=20)
        c.request("POST", "/api/hello", json.dumps({"name": "Tablet"}).encode(), {"X-Drop-Token": TOKEN, "X-Drop-Device": device})
        c.getresponse().read()
        c.close()

    a.k("click", id="SendText")
    a.wait(lambda s: s["field"] is not None)
    words = "first line\nsecond \u00e9"
    a.k("type", text=words)
    a.shot("writing")
    someone("tabletOfTheTest012345678")
    st = a.wait(lambda s: s["asks"] and s["field"] is None)
    check("a question: the text field leaves its place", st["asks"] == ["Tablet"] and st["field"] is None and st["composing"], (st["asks"], st["field"]))
    a.shot("question")
    a.k("keydown", vk=0x1B)
    st = a.wait(lambda s: s["field"] is not None)
    check("Esc refuses, and the text is back", not st["asks"] and st["composing"] and st["field"] == words, (st["asks"], st["field"]))
    someone("laptopOfTheTest012345678")
    a.wait(lambda s: s["asks"] and s["field"] is None)
    a.k("click", id="Allow")
    st = a.wait(lambda s: s["field"] is not None)
    check("allowed: the text is back too", st["field"] == words, st["field"])
    a.k("click", id="ComposeCancel")
    a.wait(lambda s: not s["composing"])
    a.k("click", id="SendText")
    st = a.wait(lambda s: s["field"] is not None)
    check("cancelled, then a new text: empty", st["field"] == "", st["field"])
    a.k("click", id="ComposeCancel")

    # the pictures of what arrives leave the memory with the lines
    for n in range(5):
        ask(port, "POST", "/api/upload?name=photo%d.png" % n, png(40 * n))
    st = a.wait(lambda s: s["pictures"] >= 5)
    check("five photos, five pictures", st["pictures"] == 5, st["pictures"])
    a.shot("photos")
    a.k("click", id="ClearHistory")
    now = a.k("state")["pictures"]
    time.sleep(1.2)
    st = a.k("state")
    check("cleared: no picture left, only what is offered", (now, st["pictures"], [h["state"] for h in st["history"]]) == (0, 0, ["Shared"]), (now, st["pictures"], st["history"]))

    # the folder cannot be opened
    lost = os.path.join(ROOT, "a file", "in")
    open(os.path.join(ROOT, "a file"), "w").close()
    a.k("set", key="folder", value=lost)
    code, body = ask(port, "POST", "/api/upload?name=photo.jpg", b"x" * 1000)
    st = a.wait(lambda s: s["toast"])
    check("a folder that cannot be opened: the phone and the PC say so", code >= 400 and st["toast"], (code, body, st["toast"]))
    a.shot("no-folder")

    # the window closes in the middle of a file
    a.k("set", key="folder", value=inbox)
    there = sorted(os.listdir(inbox))
    s = part(port, "late.mp4", "fedcba9876543210fedcba9876543210", 0, film, 5 << 20)
    a.wait(lambda s: s["awake"])
    check("a file on its way", len(os.listdir(inbox)) == len(there) + 1, os.listdir(inbox))
    begun = time.time()
    a.close()
    s.close()
    check("closed at once, and nothing of it stays", time.time() - begun < 5 and sorted(os.listdir(inbox)) == there, (time.time() - begun, os.listdir(inbox)))
    last = json.load(open(os.path.join(ROOT, "data", "history.json"), encoding="utf-8"))[0]
    check("the history says it failed", (last["name"], last["state"]) == ("late.mp4", "Failed"), last)
finally:
    if a and a.p.poll() is None:
        a.close()
    shutil.rmtree(ROOT, ignore_errors=True)
print("%d passed, %d failed" % (passed, len(failed)))
sys.exit(1 if failed else 0)
