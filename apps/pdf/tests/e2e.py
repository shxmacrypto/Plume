# -*- coding: utf-8 -*-
"""Plume PDF end to end: a text box in several alphabets saved and read back, the annotations of a file moved, changed
and deleted, a password set, kept, changed and removed, a file changed by another program while it is open. Then: a
file opened while a question is asked about another, the page a menu was opened on, the page a file was left on, boxes
that exclude each other, typed text taken back, a signed file, a very tall page, a window closed while it prints.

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
u32 = ctypes.windll.user32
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
    def __init__(self, port=PORT, wait=True, args=(), **more):
        env = {k: v for k, v in os.environ.items() if not k.startswith("PLUME_")}
        env.update(LOCALAPPDATA=os.path.join(ROOT, "local"), APPDATA=os.path.join(ROOT, "roaming"), PLUME_PDF_DIR=os.path.join(ROOT, "data"),
                   PLUME_PDF_NOACTIVATE="1", PLUME_PDF_TEST_PORT=str(port), PLUME_SUITE_LANG=LANG, PLUME_SUITE_THEME=THEME, **more)
        self.p = subprocess.Popen([EXE, *args], env=env)
        for _ in range(150 if wait else 0):
            try:
                self.s = socket.create_connection(("127.0.0.1", port), timeout=60)
                break
            except OSError:
                time.sleep(0.1)
        if wait:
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
        if SHOTS:
            os.makedirs(SHOTS, exist_ok=True)
            self.picture().save(os.path.join(SHOTS, "%s-%s-%s.png" % (name, THEME, LANG)))

    def picture(self):
        """The window as it is drawn (Windows gives a white picture of a window that no screen shows)."""
        from PIL import Image
        time.sleep(0.9)
        f = os.path.join(ROOT, "picture.bmp")
        if os.path.exists(f):
            os.remove(f)
        self.k("shot", file=f)
        end = time.time() + 10
        while not os.path.exists(f):
            assert time.time() < end, "no picture"
            time.sleep(0.05)
        with Image.open(f) as im:
            return im.convert("RGB")

    def ask_to_close(self):
        """As with Alt+F4."""
        u32.PostMessageW(ctypes.c_void_p(self.k("state")["hwnd"]), 0x0010, 0, 0)

    def drop(self, path):
        """As from File Explorer, on the pages."""
        k32 = ctypes.windll.kernel32
        k32.GlobalAlloc.restype = k32.GlobalLock.restype = ctypes.c_void_p
        k32.GlobalAlloc.argtypes = [ctypes.c_uint, ctypes.c_size_t]
        k32.GlobalLock.argtypes = k32.GlobalUnlock.argtypes = [ctypes.c_void_p]
        data = (20).to_bytes(4, "little") + bytes(12) + (1).to_bytes(4, "little") + (path + "\0\0").encode("utf-16-le")
        mem = k32.GlobalAlloc(0x42, len(data))
        ctypes.memmove(k32.GlobalLock(mem), data, len(data))
        k32.GlobalUnlock(mem)
        u32.PostMessageW(ctypes.c_void_p(self.k("state")["hwnd"]), 0x0233, ctypes.c_void_p(mem), 0)

    def size(self, w, h):
        u32.SetWindowPos(ctypes.c_void_p(self.k("state")["hwnd"]), None, 0, 0, w, h, 0x0016)
        time.sleep(0.3)
        self.k("repaint")
        time.sleep(0.2)

    def close(self):
        self.k("close_tab", i=0, force=True)
        u32.PostMessageW(ctypes.c_void_p(self.k("state")["hwnd"]), 0x0010, 0, 0)
        try:
            self.p.wait(10)
        except subprocess.TimeoutExpired:
            self.p.kill()


def pdf(path, objs):
    """A file made of these objects (numbered from 1; the first is the catalog)."""
    out, at = b"%PDF-1.7\n", []
    for i, o in enumerate(objs):
        at.append(len(out))
        out += b"%d 0 obj\n" % (i + 1) + (o if isinstance(o, bytes) else o.encode("latin-1")) + b"\nendobj\n"
    table = "".join("%010d 00000 n \n" % x for x in at)
    out += ("xref\n0 %d\n0000000000 65535 f \n%strailer\n<< /Root 1 0 R /Size %d >>\nstartxref\n%d\n%%%%EOF\n" % (len(objs) + 1, table, len(objs) + 1, len(out))).encode()
    with open(path, "wb") as f:
        f.write(out)
    return path


def stream(text, more=""):
    return "<< %s /Length %d >>\nstream\n%s\nendstream" % (more, len(text), text)


def book(path, n, w=595, h=842):
    """`n` pages with their number."""
    kids = " ".join("%d 0 R" % (4 + 2 * i) for i in range(n))
    objs = ["<< /Type /Catalog /Pages 2 0 R >>", "<< /Type /Pages /Count %d /Kids [%s] /MediaBox [0 0 %d %d] >>" % (n, kids, w, h),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"]
    for i in range(n):
        objs += ["<< /Type /Page /Parent 2 0 R /Contents %d 0 R /Resources << /Font << /F 3 0 R >> >> >>" % (5 + 2 * i),
                 stream("BT /F 20 Tf 60 %d Td (Leaf %d) Tj ET" % (h - 80, i + 1))]
    return pdf(path, objs)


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
    a.close()

    # ---- a file opened while something is asked about another ----
    a = App()
    appendix = os.path.join(F, "appendix.pdf")
    a.open(appendix)
    a.k("tool", name="Ink")
    a.k("drag", page=0, **{"from": [100, 300], "to": [300, 340]})
    a.open(report)
    tabs = lambda: {t["name"]: t for t in a.k("state")["tabs"]}
    shown = lambda: (lambda s: s["tabs"][s["cur"]]["name"])(a.k("state"))
    a.k("tool", name="Note")
    a.k("place", page=0, at=[300, 200])
    a.k("type", text="A long remark")
    a.k("open", path=appendix)
    check("the question stays on its file", shown() == "report.pdf" and "NoteText" in (a.k("state")["modal"] or ""), (shown(), a.k("state")["modal"]))
    a.k("key", vk=0x09, ctrl=True)
    check("no other tab meanwhile", shown() == "report.pdf")
    a.k("click", id="ModalOk")
    t = tabs()
    check("the words are in the note they were typed for", [n["text"] for n in t["report.pdf"]["annots"]] == ["A long remark"], t["report.pdf"]["annots"])
    check("the file opened meanwhile shows then, as it was", shown() == "appendix.pdf" and [n["kind"] for n in t["appendix.pdf"]["annots"]] == ["Ink"], (shown(), t["appendix.pdf"]["annots"]))
    a.k("switch", i=1)
    a.k("tool", name="Note")
    a.k("place", page=0, at=[300, 260])
    a.k("open", path=appendix)
    a.k("click", id="ModalCancel")
    t = tabs()
    check("Cancel takes the empty note away, and nothing of the other file",
          (len(t["report.pdf"]["annots"]), len(t["appendix.pdf"]["annots"]), t["appendix.pdf"]["undo"]) == (1, 1, 1), t)
    # (as after Windows' dialog: the place chosen was for the first file)
    copy = os.path.join(F, "copy of the report.pdf")
    a.k("switch", i=0)
    check("the copy asked for one file has its pages", a.k("save_as", path=copy, tab=t["report.pdf"]["id"])["ok"] and shown() == "copy of the report.pdf", shown())
    _, t = a.wait(lambda s, t: t["status"] == "Ready" and t["texts_ready"] and not t["dirty"])
    check("all of them, and the note", t["pages"] == 8 and [o["text"] for o in t["old"]] == ["A long remark"], (t["pages"], t["old"]))
    check("the other keeps its name and its change", tabs()["appendix.pdf"]["dirty"])
    a.k("tool", name="Note")
    a.k("place", page=0, at=[300, 260])
    a.k("type", text="Nearly lost")
    a.ask_to_close()
    st, _ = a.wait(lambda s, t: "ConfirmQuit" in (s["modal"] or ""))
    a.k("click", id="ModalCancel")
    check("words being typed stay when the window is asked to close, and the answer is no", [n["text"] for n in a.tab()["annots"]] == ["Nearly lost"], a.tab()["annots"])
    a.k("tool", name="Hand")
    a.k("click", id='Btn("more")')
    answer = ctypes.c_size_t(7)
    u32.SendMessageTimeoutW(ctypes.c_void_p(a.k("state")["hwnd"]), 0x0011, 0, 0, 2, 5000, ctypes.byref(answer))
    st, _ = a.wait(lambda s, t: "ConfirmQuit" in (s["modal"] or ""))
    check("the end of the session waits for the answer", answer.value == 0 and "ConfirmQuit" in (st["modal"] or ""), (answer.value, st["modal"]))
    check("a menu that was open gives its keys to the question", not st["menu"], st["menu"])
    a.k("click", id="ModalCancel")
    form = os.path.join(F, "form.pdf")
    a.drop(form)
    _, t = a.wait(lambda s, t: t["name"] == "form.pdf" and t["status"] == "Ready", 5)
    check("a file dropped on the window opens", t["name"] == "form.pdf", t["name"])
    a.k("close_tab", i=2, force=True)

    # ---- the page under the pointer ----
    firsts = lambda t: [x.split(":")[0].replace("Chapter ", "") for x in t["page_texts"]]
    a.k("close_tab", i=0, force=True)
    a.k("close_tab", i=0, force=True)
    a.open(report)
    a.k("click", id="Thumb(2)")
    a.k("page", n=6)
    time.sleep(0.4)
    a.k("rclick", id="Page(6)")
    a.shot("page-menu")
    a.k("click", id="Menu(3)")
    _, t = a.wait(lambda s, t: t["pages"] == 7 and t["texts_ready"] and t["status"] == "Ready")
    check("Delete in the menu of a page deletes this page", firsts(t) == list("1234568"), firsts(t))
    a.k("key", vk=0x5A, ctrl=True)
    a.wait(lambda s, t: t["pages"] == 8 and t["texts_ready"] and t["status"] == "Ready")
    a.k("select", pages=[1, 6])
    a.k("page", n=6)
    time.sleep(0.4)
    a.k("rclick", id="Page(6)")
    a.k("click", id="Menu(3)")
    _, t = a.wait(lambda s, t: t["pages"] == 6 and t["texts_ready"] and t["status"] == "Ready")
    check("on one of the pages selected: all of them", firsts(t) == list("134568"), firsts(t))
    # each page keeps its text while the text is read again
    a.k("select", pages=[0])
    a.k("delete")
    t = a.tab()
    check("the texts follow their pages at once", firsts(t) == list("34568"), (firsts(t), t["texts_ready"]))
    a.k("close_tab", i=0, force=True)

    # ---- the page a file was left on ----
    long, other = book(os.path.join(F, "long.pdf"), 200), book(os.path.join(F, "other.pdf"), 30)
    a.open(other)
    a.k("page", n=12)
    a.open(long)
    a.k("page", n=99)
    page = lambda: a.k("state")["page"]
    seen = []
    for w, h in [(1900, 1000), (800, 600), (1180, 800)]:
        a.size(w, h)
        seen.append(page())
    a.k("click", id='Btn("sidebar")')
    time.sleep(0.4)
    seen.append(page())
    a.k("click", id='Btn("sidebar")')
    time.sleep(0.4)
    seen.append(page())
    check("the page stays when the window or the column changes", seen == [99] * 5, seen)
    seen = []
    for turn in range(4):
        a.ask_to_close()
        a.p.wait(15)
        a = App()
        a.k("open", path=other)
        a.k("open", path=long)
        if turn == 1:
            a.size(1900, 1000)
        a.wait(lambda s, t: t["status"] == "Ready" and t["texts_ready"] and s["render_pending"] == 0)
        time.sleep(0.4)
        seen.append(page())
    check("a file opens on the page it was left on, again and again", seen == [99] * 4, seen)
    a.k("switch", i=0)
    a.wait(lambda s, t: t["status"] == "Ready" and t["name"] == "other.pdf")
    time.sleep(0.4)
    check("and one whose tab was never shown keeps its page", page() == 12, page())

    # ---- pages still being drawn ----
    a.k("switch", i=1)
    a.wait(lambda s, t: t["status"] == "Ready")
    a.k("zoom", z=0.1)
    for _ in range(6):
        time.sleep(0.05)
        a.k("switch", i=1)
        a.k("repaint")
    st, _ = a.wait(lambda s, t: s["inflight"] == 0 and s["render_pending"] == 0, 30)
    check("no page is waited for that will not come", st["inflight"] == 0, st["inflight"])

    # ---- forms ----
    a.open(form)
    place = lambda n: next(i for i, f in enumerate(a.tab()["fields"]) if f["name"] == n)
    pending = lambda n: a.tab()["fields"][place(n)]["pending"]
    a.k("click", id="Field(%d)" % place("agree"))
    a.k("click", id="Field(%d)" % place("name"))
    check("a field opened is not a change", a.tab()["undo"] == 1, a.tab()["undo"])
    for s in ("A", "Ad", "Ada"):
        a.k("type", text=s)
    a.k("key", vk=0x5A, ctrl=True)
    check("Ctrl+Z takes the text back, not the box ticked before", (pending("name"), pending("agree")) == (None, "Check(true)"), a.tab()["fields"])
    a.k("click", id="Field(%d)" % place("name"))
    a.k("type", text="Eve")
    check("typing forgets what was undone", (a.tab()["redo"], a.tab()["undo"]) == (0, 2), (a.tab()["redo"], a.tab()["undo"]))
    a.k("close_tab", i=2, force=True)
    tick = lambda s, x: "<< /Type /Annot /Subtype /Widget /P 3 0 R /F 4 /Parent 7 0 R /Rect [%d 600 %d 630] /AS /Off /AP << /N << /%s 5 0 R /Off 6 0 R >> >> >>" % (x, x + 30, s)
    boxes = pdf(os.path.join(F, "boxes.pdf"), [
        "<< /Type /Catalog /Pages 2 0 R /AcroForm << /Fields [7 0 R] >> >>", "<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 595 842] >>",
        "<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Annots [8 0 R 9 0 R] >>", stream("q Q"),
        stream("0 g 8 8 14 14 re f", "/Type /XObject /Subtype /Form /BBox [0 0 30 30]"), stream("", "/Type /XObject /Subtype /Form /BBox [0 0 30 30]"),
        "<< /FT /Btn /T (married) /V /Off /Kids [8 0 R 9 0 R] >>", tick("Yes", 100), tick("No", 200)])
    a.open(boxes)
    a.k("click", id="Field(1)")
    a.shot("boxes-no")
    first = pending("married")
    done = os.path.join(F, "boxes done.pdf")
    a.save(done)
    on = [f["on"] for f in a.tab()["fields"]]
    check("No is ticked alone, and written so", (first, on) == ('Radio(Some([78, 111]))', [False, True]), (first, on))
    a.k("click", id="Field(0)")
    a.save(done)
    check("then Yes alone", [f["on"] for f in a.tab()["fields"]] == [True, False], a.tab()["fields"])
    a.k("close_tab", i=2, force=True)

    # ---- a file signed by another program ----
    def signed(name):
        return pdf(os.path.join(F, name), [
            "<< /Type /Catalog /Pages 2 0 R /AcroForm << /Fields [5 0 R] /SigFlags 3 >> >>", "<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 595 842] >>",
            "<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Annots [5 0 R] >>", stream("q Q"),
            "<< /Type /Annot /Subtype /Widget /FT /Sig /T (s) /P 3 0 R /F 132 /Rect [0 0 0 0] /V 6 0 R >>",
            "<< /Type /Sig /Filter /Adobe.PPKLite /ByteRange [0 10 20 30] /Contents <00> >>"])
    contract = signed("contract.pdf")
    before = open(contract, "rb").read()
    a.open(contract)
    a.k("tool", name="Ink")
    a.k("drag", page=0, **{"from": [100, 300], "to": [300, 340]})
    a.k("key", vk=0x53, ctrl=True)
    check("replacing a signed file says so", "signed: true" in (a.k("state")["modal"] or ""), a.k("state")["modal"])
    a.shot("signed")
    a.k("click", id="ModalCancel")
    a.k("close_tab", i=2)
    a.k("click", id="ModalAlt")
    check("closing it with Save too, and nothing is written yet", "signed: true" in (a.k("state")["modal"] or "") and open(contract, "rb").read() == before, a.k("state")["modal"])
    a.k("click", id="ModalOk")
    st, _ = a.wait(lambda s, t: len(s["tabs"]) == 2)
    check("then it is saved and closed", len(st["tabs"]) == 2 and open(contract, "rb").read() != before, len(st["tabs"]))

    # ---- a web page kept as one page ----
    tall = pdf(os.path.join(F, "tall.pdf"), ["<< /Type /Catalog /Pages 2 0 R >>", "<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 600 14400] >>",
                                             "<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>", stream("0.2 0.5 0.2 rg 0 0 600 14400 re f")])
    a.size(1900, 1000)
    a.open(tall)
    a.wait(lambda s, t: s["inflight"] == 0 and s["render_pending"] == 0 and t["status"] == "Ready")
    im = a.picture()
    got = im.getpixel((im.width * 6 // 10, im.height // 2))
    check("a very tall page is drawn", abs(got[1] - 128) < 12 and got[0] < 70, got)
    a.shot("tall")
    a.k("close_tab", i=2, force=True)
    a.close()

    # ---- the words of a note of the file, nothing else changed, and the window asked to close ----
    a = App()
    a.open(again)
    a.k("rclick", id="Old(%d)" % at("Text"))
    a.k("click", id="Menu(0)")
    a.ask_to_close()
    try:
        code = a.p.wait(10)
    except subprocess.TimeoutExpired:
        code = "still there"
    check("a note only opened does not hold the window", code == 0, code)
    if code == "still there":
        a.p.kill()
    a = App()
    a.open(again)
    a.k("rclick", id="Old(%d)" % at("Text"))
    a.k("click", id="Menu(0)")
    a.k("type", text="Not saved yet")
    a.ask_to_close()
    time.sleep(1.5)
    there = a.p.poll() is None
    check("words typed in a note of the file hold it", there and "ConfirmQuit" in (a.k("state")["modal"] or ""), a.p.poll())
    if there:
        a.k("click", id="ModalCancel")
        _, t = a.wait(lambda s, t: any(o["text"] == "Not saved yet" for o in t["old"]), 5)
        check("and stay when the answer is no", any(o["text"] == "Not saved yet" for o in t["old"]) and t["dirty"], t["old"])
        a.close()

    # ---- the one window, and a document being printed ----
    a = App(PLUME_PDF_TEST_PLACE="1", PLUME_PDF_TEST_PRINT="6000")
    a.open(report)
    b = App(PORT + 1, False, [appendix], PLUME_PDF_TEST_PLACE="1")
    try:
        code = b.p.wait(10)
    except subprocess.TimeoutExpired:
        b.p.kill()
        code = "still there"
    # (a file still being opened is not printed)
    st, _ = a.wait(lambda s, t: len(s["tabs"]) == 2 and t["status"] == "Ready")
    check("a second start hands its file over and ends", code == 0 and [t["name"] for t in st["tabs"]] == ["report.pdf", "appendix.pdf"], (code, st["tabs"]))
    a.k("print")
    printing = time.time()
    a.ask_to_close()
    b = None
    time.sleep(1)
    check("the window closed, the document goes on", a.p.poll() is None, a.p.poll())
    begun = time.time()
    b = App(PORT + 1, args=[appendix], PLUME_PDF_TEST_PLACE="1")
    b.wait(lambda s, t: t.get("status") == "Ready")
    check("a new window opens at once meanwhile", time.time() - begun < 4 and a.p.poll() is None, (time.time() - begun, a.p.poll()))
    code = a.p.wait(20)
    check("and the first ends after the last page", code == 0 and 5.5 < time.time() - printing < 12, (code, time.time() - printing))
    a = b
finally:
    if a and a.p.poll() is None:
        a.close()
    shutil.rmtree(ROOT, ignore_errors=True)
print("%d passed, %d failed" % (passed, len(failed)))
sys.exit(1 if failed else 0)
