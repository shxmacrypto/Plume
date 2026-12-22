# -*- coding: utf-8 -*-
"""Plume PDF end to end: a text box in several alphabets saved and read back, the annotations of a file moved, changed
and deleted, a password set, kept, changed and removed, a file changed by another program while it is open.

    cargo build --profile fast -p plume-pdf --features test-hook
    python apps/pdf/tests/e2e.py <plume-pdf.exe> [--port 47781] [--shots <folder>] [--lang en] [--theme dark]

Everything in a temporary folder; no focus, no printer, no real settings. The text of a saved file is also read by
`pdftotext` when this PC has it."""
import ctypes, ctypes.wintypes as wt, json, os, shutil, socket, subprocess, sys, tempfile, time

sys.stdout.reconfigure(encoding="utf-8")


def arg(name, default=None):
    return sys.argv[sys.argv.index(name) + 1] if name in sys.argv else default


EXE, PORT, SHOTS = os.path.abspath(sys.argv[1]), int(arg("--port", "47781")), arg("--shots")
LANG, THEME = arg("--lang", "en"), arg("--theme", "dark")
ROOT = tempfile.mkdtemp(prefix="plume-pdf-e2e-")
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
        env.update(LOCALAPPDATA=os.path.join(ROOT, "local"), APPDATA=os.path.join(ROOT, "roaming"), PLUME_PDF_DIR=os.path.join(ROOT, "data"),
                   PLUME_PDF_NOACTIVATE="1", PLUME_PDF_TEST_PORT=str(PORT), PLUME_SUITE_LANG=LANG, PLUME_SUITE_THEME=THEME)
        self.p = subprocess.Popen([EXE], env=env)
        for _ in range(150):
            try:
                self.s = socket.create_connection(("127.0.0.1", PORT), timeout=60)
                break
            except OSError:
                time.sleep(0.1)
        self.f = self.s.makefile("rw", encoding="utf-8", newline="\n")

    def k(self, cmd, **more):
        end = time.time() + 5
        while True:
            self.f.write(json.dumps({"cmd": cmd, **more}) + "\n")
            self.f.flush()
            r = json.loads(self.f.readline())
            # (what a click just opened is not drawn yet)
            if cmd not in ("click", "rclick") or "error" not in r or time.time() > end:
                return r
            time.sleep(0.05)

    def tab(self):
        s = self.k("state")
        return s["tabs"][s["cur"]] if s["tabs"] else {}

    def wait(self, test, secs=20):
        end = time.time() + secs
        while True:
            st = self.k("state")
            t = st["tabs"][st["cur"]] if st["tabs"] else {}
            if test(st, t) or time.time() > end:
                return st, t
            time.sleep(0.05)

    def open(self, path):
        self.k("open", path=path)
        return self.wait(lambda s, t: t.get("path") == path and (t["texts_ready"] and t["status"] == "Ready" or s["modal"]))[1]

    def save(self, path):
        ok = self.k("save_as", path=path)["ok"]
        self.wait(lambda s, t: t.get("status") == "Ready" and t["texts_ready"] and not t["dirty"])
        return ok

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
        self.k("close_tab", i=0, force=True)
        u32.PostMessageW(ctypes.c_void_p(self.k("state")["hwnd"]), 0x0010, 0, 0)
        try:
            self.p.wait(10)
        except subprocess.TimeoutExpired:
            self.p.kill()


def words(path, pw=None):
    """The text of a file, by another program."""
    tool = shutil.which("pdftotext")
    if not tool:
        return None
    r = subprocess.run([tool, "-enc", "UTF-8", *(["-upw", pw] if pw else []), path, "-"], capture_output=True)
    return r.stdout.decode("utf-8", "replace") if r.returncode == 0 else ""


PW = "lantern 7!"
TEXT = "Zażółć gęślą jaźń, İstanbul’da ığdır\n日本語のテキスト、中文文本\nΕλλάδα, Привет"
a = None
try:
    F = os.path.join(ROOT, "files")
    a = App()
    a.k("make_samples", dir=F)
    report = os.path.join(F, "report.pdf")
    t = a.open(report)
    check("the file opens", t["pages"] == 8 and t["editable"], t)

    # ---- any alphabet ----
    a.k("tool", name="Text")
    a.k("drag", page=0, **{"from": [80, 240], "to": [430, 330]})
    a.k("type", text=TEXT)
    a.shot("text-typed")
    a.k("click", id="ModalOk")
    a.k("tool", name="Note")
    a.k("place", page=0, at=[500, 120])
    a.k("type", text="Une note à garder")
    a.k("click", id="ModalOk")
    a.k("tool", name="Highlight")
    a.k("drag", page=0, **{"from": [70, 100], "to": [300, 125]})
    a.k("click", id="Mark(1)")
    a.k("drag", page=0, **{"from": [70, 150], "to": [400, 165]})
    a.k("click", id="Mark(2)")
    a.k("drag", page=0, **{"from": [70, 170], "to": [400, 182]})
    a.shot("marks")
    a.k("click", id="Mark(0)")
    a.k("tool", name="Hand")
    saved = os.path.join(F, "saved.pdf")
    check("saved", a.save(saved))
    t = a.tab()
    kinds = sorted(o["kind"] for o in t["old"])
    check("what was written is in the file, and can be taken again", kinds == ["FreeText", "Highlight", "StrikeOut", "Text", "Underline"] and not t["annots"], t["old"])
    a.shot("text-saved")
    got = words(saved)
    if got is None:
        print("SKIP pdftotext: not on this PC")
    else:
        flat = "".join(got.split())
        check("another reader finds every alphabet", all("".join(l.split()) in flat for l in TEXT.split("\n")), got[:400])

    # ---- the annotations of the file ----
    at = lambda kind: next((i for i, o in enumerate(a.tab()["old"]) if o["kind"] == kind), None)
    box = a.tab()["old"][at("FreeText")]["rect"]
    a.k("place", page=0, at=[box[0] + 20, box[1] + 20])
    a.shot("old-selected")
    a.k("drag", page=0, **{"from": [box[0] + 20, box[1] + 20], "to": [box[0] + 60, box[1] + 90]})
    _, t = a.wait(lambda s, t: t["status"] == "Ready" and t["old"] and abs(t["old"][at("FreeText")]["rect"][1] - box[1] - 70) < 1.5)
    new = t["old"][at("FreeText")]["rect"]
    check("a text box of the file moves with the pointer", abs(new[0] - box[0] - 40) < 1.5 and abs(new[1] - box[1] - 70) < 1.5, (box, new))
    a.shot("old-moved")
    a.k("rclick", id="Old(%d)" % at("Text"))
    a.shot("old-menu")
    check("its menu: change its words, delete it", len(a.k("state")["menu"] or []) == 2, a.k("state")["menu"])
    a.k("click", id="Menu(0)")
    check("the words of a note open", "OldText" in (a.k("state")["modal"] or ""), a.k("state")["modal"])
    a.shot("old-words")
    a.k("type", text="Zmieniona notatka")
    a.k("click", id="ModalOk")
    _, t = a.wait(lambda s, t: any(o["text"] == "Zmieniona notatka" for o in t["old"]))
    check("the note has its new words", any(o["text"] == "Zmieniona notatka" for o in t["old"]), t["old"])
    a.k("click", id="Old(%d)" % at("Highlight"))
    a.k("key", vk=0x2E)
    _, t = a.wait(lambda s, t: len(t["old"]) == 4)
    check("Delete takes the highlight away", at("Highlight") is None and len(t["old"]) == 4, t["old"])
    a.k("key", vk=0x5A, ctrl=True)
    _, t = a.wait(lambda s, t: len(t["old"]) == 5)
    check("Ctrl+Z brings it back", len(t["old"]) == 5, t["old"])
    a.k("key", vk=0x59, ctrl=True)
    a.wait(lambda s, t: len(t["old"]) == 4)
    again = os.path.join(F, "again.pdf")
    check("saved again", a.save(again))
    t = a.tab()
    check("the file has the changes", sorted(o["kind"] for o in t["old"]) == ["FreeText", "StrikeOut", "Text", "Underline"] and any(o["text"] == "Zmieniona notatka" for o in t["old"]), t["old"])

    # ---- a password ----
    a.k("click", id='Btn("more")')
    a.shot("menu")
    menu = a.k("state")["menu"]
    a.k("click", id="Menu(%d)" % menu.index(next(m for m in menu if m.startswith({"en": "Password", "fr": "Mot de passe", "de": "Passwort"}[LANG]))))
    a.shot("password-new")
    a.k("type", text=PW)
    a.k("click", id="ModalOk")
    a.shot("password-again")
    a.k("type", text="something else")
    a.k("click", id="ModalOk")
    check("two passwords that differ are asked again", "wrong: true" in (a.k("state")["modal"] or ""), a.k("state")["modal"])
    a.shot("password-differ")
    for _ in range(2):
        a.k("type", text=PW)
        a.k("click", id="ModalOk")
    t = a.tab()
    check("the password waits for the save", a.k("state")["modal"] is None and t["protect"] == "New" and t["dirty"], (a.k("state")["modal"], t["protect"]))
    locked = os.path.join(F, "locked.pdf")
    check("saved with its password", a.save(locked))
    p = a.k("protection", path=locked, pw=PW)
    check("AES-256, revision 6", p.get("opens") and p["state"]["revision"] == 6, p)
    check("nothing opens it without the password", not a.k("protection", path=locked)["opens"] and not a.k("protection", path=locked, pw="nope")["opens"])
    got = words(locked, PW)
    if got is not None:
        check("another reader opens it with the password, not without", "lighthouse" in got and words(locked) == "", got[:80])
    a.k("close_tab", i=0, force=True)
    a.k("open", path=locked)
    st, _ = a.wait(lambda s, t: "Password" in (s["modal"] or ""))
    check("opened again, it asks", "Password" in (st["modal"] or ""), st["modal"])
    a.k("password", pw=PW)
    _, t = a.wait(lambda s, t: t.get("status") == "Ready" and t["texts_ready"] and t["editable"])
    check("and shows with its password", t["pages"] == 8 and t["editable"] and len(t["old"]) == 4, t)
    a.shot("password-opened")
    a.k("rotate", delta=90)
    a.wait(lambda s, t: t["rotations"][0] == 90 and t["status"] == "Ready")
    kept = os.path.join(F, "kept.pdf")
    check("changed and saved", a.save(kept))
    p = a.k("protection", path=kept, pw=PW)
    check("a change keeps the protection", p.get("opens") and p["state"]["revision"] == 6 and not a.k("protection", path=kept)["opens"], p)
    a.k("click", id='Btn("more")')
    a.k("click", id="Menu(%d)" % menu.index(next(m for m in menu if m.startswith({"en": "Password", "fr": "Mot de passe", "de": "Passwort"}[LANG]))))
    a.shot("password-remove")
    a.k("click", id="ModalAlt")
    check("the protection can be removed", a.tab()["protect"] == "Remove", a.tab()["protect"])
    free = os.path.join(F, "free.pdf")
    check("saved without it", a.save(free))
    p = a.k("protection", path=free)
    check("the file opens freely", p.get("opens") and p["state"] is None, p)

    # ---- another program writes the file ----
    a.k("rotate", delta=90)
    a.wait(lambda s, t: t["rotations"][0] == 180 and t["status"] == "Ready")
    time.sleep(0.1)
    shutil.copyfile(report, free)
    os.utime(free, (time.time() + 5, time.time() + 5))
    a.k("key", vk=0x53, ctrl=True)
    check("saving over it says it changed", "changed: true" in (a.k("state")["modal"] or ""), a.k("state")["modal"])
    a.shot("changed-outside")
    a.k("key", vk=0x1B)
    check("and leaves it alone", open(free, "rb").read() == open(report, "rb").read())
finally:
    if a and a.p.poll() is None:
        a.close()
    shutil.rmtree(ROOT, ignore_errors=True)
print("%d passed, %d failed" % (passed, len(failed)))
sys.exit(1 if failed else 0)
