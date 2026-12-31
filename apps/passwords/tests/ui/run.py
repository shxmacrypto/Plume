# Drives the window of Plume Passwords through its test hook, with a vault made for the test in a folder of its own: the
# person's vault, clipboard, keyboard, mouse, registry and Windows Hello are not touched.
#   cargo build --profile fast -p plume-passwords --features test-hook
#   python apps/passwords/tests/ui/run.py [program] [folder for the pictures]
# On another Windows desktop (docs/ai/global/testing.md), or its window comes on the screen.
import csv, ctypes, json, os, shutil, socket, struct, subprocess, sys, tempfile, time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", "..", ".."))
EXE = sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "target", "fast", "plume-passwords.exe")
T = tempfile.mkdtemp(prefix="plume-passwords-ui-")
PICS = sys.argv[2] if len(sys.argv) > 2 else os.path.join(T, "pictures")
os.makedirs(PICS, exist_ok=True)
MASTER, SECOND = "test master one", "test master two"
KEY = "GEZDGNBVGY3TQOJQ"
bad, n = [], 0


def check(what, ok, more=""):
    global n
    n += 1
    print(("PASS " if ok else "FAIL ") + what + ("" if ok else "   " + str(more)[:900]), flush=True)
    if not ok:
        bad.append(what)


class App:
    """One run of the program. `data`: its folder, kept from one run to the next."""

    def __init__(self, data, port=47747, lang="en", theme="dark", **more):
        self.data = data
        os.makedirs(data, exist_ok=True)
        f = os.path.join(data, "settings.json")
        if not os.path.exists(f):
            json.dump({"lang": lang, "theme": theme, "keep_running": False}, open(f, "w"))
        env = {k: v for k, v in os.environ.items() if not k.startswith("PLUME_")}
        env.update(PLUME_PASSWORDS_DIR=data, PLUME_PASSWORDS_TEST_PORT=str(port), PLUME_PASSWORDS_NOACTIVATE="1", PLUME_SUITE_GLASS="0",
                   PLUME_PASSWORDS_FAKE_CLIPBOARD="1", PLUME_PASSWORDS_FAKE_INPUT=os.path.join(T, "typed.txt"), PLUME_PASSWORDS_ALTGR="-",
                   PLUME_PASSWORDS_FAKE_HELLO="0", PLUME_PASSWORDS_RUN_KEY="Software\\PlumePasswordsTestNothingHere")
        env.update(more)
        self.p = subprocess.Popen([EXE], env=env)
        for _ in range(300):
            try:
                self.s = socket.create_connection(("127.0.0.1", port), 40)
                break
            except OSError:
                time.sleep(0.05)
        self.f = self.s.makefile("rw", encoding="utf-8", newline="\n")
        self.until(lambda s: s["paints"] > 0, "a first image")

    def cmd(self, c, **k):
        self.f.write(json.dumps(dict(k, cmd=c)) + "\n")
        self.f.flush()
        return json.loads(self.f.readline())

    def state(self):
        return self.cmd("state")

    def until(self, f, what, seconds=30):
        end = time.time() + seconds
        while True:
            s = self.state()
            if f(s):
                return s
            if time.time() > end:
                check("waiting for " + what, False, json.dumps({k: v for k, v in s.items() if k not in ("subs", "settings", "lang_list")}))
                return s
            time.sleep(0.03)

    def click(self, id):
        r = self.cmd("click", id=id)
        if "ok" not in r:
            check("a click on " + id, False, [h["id"] for h in self.cmd("hits")])

    def fill(self, field, text):
        self.click(f"Field({field})")
        for _ in range(100):
            r = self.cmd("type", text=text)
            if "ok" in r:
                return
            time.sleep(0.02)
        check("typing in " + field, False, r)

    def key(self, vk, **k):
        self.cmd("key", vk=vk, **k)

    def select(self, title):
        for i in range(self.state()["visible"]):
            self.cmd("select", i=i)
            if self.state()["selected"]["title"] == title:
                return
        check("selecting " + title, False)

    def shot(self, name):
        f = os.path.join(PICS, name + ".bmp")
        if os.path.exists(f):
            os.remove(f)
        self.cmd("shot", file=f)
        for _ in range(200):
            if os.path.exists(f):
                return f
            time.sleep(0.02)
        check("a picture: " + name, False)

    def create(self):
        self.fill("Master", MASTER)
        self.fill("Master2", MASTER)
        self.click("Submit")
        return self.until(lambda s: s["screen"] == "Main", "a new vault")

    def unlock(self, pw=MASTER):
        self.fill("Master", pw)
        self.click("Submit")
        return self.until(lambda s: s["screen"] == "Main" or s["error"], "the unlock")

    def login(self, title, user="", pw="", url="", totp="", notes=""):
        self.click("New")
        self.click("NewKind(Login)")
        for f, v in (("Title", title), ("User", user), ("Pass", pw), ("Url", url), ("Totp", totp), ("Notes", notes)):
            if v:
                self.fill(f, v)
        self.click("Save")
        return self.until(lambda s: s["form"] is None, "the login saved")

    def end(self):
        """Quits as a person does (the window closes)."""
        try:
            self.cmd("quit")
        except (OSError, ValueError):
            pass
        return self.wait()

    def session_ends(self):
        """Windows signs out: the event, then the program is ended with no other word."""
        self.cmd("end_session")
        self.p.kill()
        self.p.wait()

    def wait(self):
        try:
            return self.p.wait(15)
        except subprocess.TimeoutExpired:
            self.p.kill()
            return None


def bmp(file):
    b = open(file, "rb").read()
    w, h = struct.unpack("<ii", b[18:26])
    return w, abs(h), b[54:]


def titles(s):
    return sorted(e["title"] for e in s["entries"])


def the_vault():
    """A long day of one vault: everything that is put in is still there at the end."""
    data = os.path.join(T, "vault")
    a = App(data)
    check("no vault: it asks to create one", a.state()["screen"] == "Create", a.state()["screen"])
    a.create()
    a.login("Shop", "me@s.test", 'p,a"ss;1', "https://shop.test/login", KEY, "first line\nsecond line")
    a.login("Mail", "me", "Correct-horse-9", "https://mail.test")
    s = a.login("Bank", "me", "Correct-horse-9", "https://bank.test")
    check("three logins", titles(s) == ["Bank", "Mail", "Shop"], titles(s))
    raw = open(os.path.join(data, "vault.ppw"), "rb").read()
    check("nothing readable in the vault's file", not any(w in raw for w in (b"Shop", b"horse", b"shop.test")))
    a.click("Nav(Report)")
    check("the report sees the password used twice", a.state()["report"] == {"weak": 1, "reused_groups": 1} or a.state()["report"]["reused_groups"] == 1, a.state()["report"])
    a.shot("report")
    a.click("Nav(All)")

    # a wrong password, then the right one
    a.click("Lock")
    s = a.unlock("not this one")
    check("a wrong master password opens nothing", s["screen"] == "Unlock" and s["error"], s["error"])
    s = a.unlock()
    check("everything is there after a lock", titles(s) == ["Bank", "Mail", "Shop"], titles(s))

    # an edit keeps the password before it; the bin keeps what is thrown
    a.select("Mail")
    a.click("Edit")
    a.fill("Pass", "Another-horse-10")
    a.click("Save")
    s = a.until(lambda s: s["form"] is None, "the edit saved")
    check("the password before is kept", [e["history"] for e in s["entries"] if e["title"] == "Mail"] == [1], s["entries"])
    a.click("Delete")
    a.click("ModalOk")
    s = a.until(lambda s: len(s["bin"]) == 1, "the bin")
    check("thrown: in the bin, no longer in the vault", len(s["entries"]) == 2 and len(s["bin"]) == 1)
    a.click("Nav(Bin)")
    a.click(f'PutBack("{s["bin"][0]["id"]}")')
    s = a.until(lambda s: not s["bin"], "back from the bin")
    check("back from the bin", titles(s) == ["Bank", "Mail", "Shop"], titles(s))
    a.click("Nav(All)")

    # another master password: the old one opens nothing any more, the copies follow
    a.click("Nav(Settings)")
    a.click('Action("password")')
    for f, v in (("ModalA", MASTER), ("ModalB", SECOND), ("ModalC", SECOND)):
        a.fill(f, v)
    a.click("ModalOk")
    s = a.until(lambda s: s["modal"] is None or s["modal_error"], "the new master password")
    check("the master password is changed", s["modal"] is None, s["modal_error"])
    a.click("Lock")
    s = a.unlock(MASTER)
    check("the old master password opens nothing", s["screen"] == "Unlock" and s["error"])
    s = a.unlock(SECOND)
    check("the new one opens everything", titles(s) == ["Bank", "Mail", "Shop"], titles(s))

    code = a.end()
    check("it quits", code == 0, code)
    a = App(data)
    s = a.unlock(SECOND)
    check("everything is there in a new run", titles(s) == ["Bank", "Mail", "Shop"], titles(s))
    # a sync program puts yesterday's file there while the vault is open: it is kept among the copies, said, and what is open is saved
    f = os.path.join(data, "vault.ppw")
    yesterday = open(f, "rb").read()
    a.cmd("select", i=0)
    a.click("Fav")
    open(f, "wb").write(yesterday)
    time.sleep(1.1)
    a.click("Fav")
    s = a.until(lambda s: "another state of the vault kept" in s["log"], "what is said of the file")
    kept = [x for x in os.listdir(os.path.join(data, "copies")) if open(os.path.join(data, "copies", x), "rb").read() == yesterday]
    check("a file put there by another program is kept, and it is said", kept and "Another program" in s["toast"], (kept, s["toast"]))
    a.shot("kept")
    a.end()

    # something deletes the file while the vault is open, and nothing is changed: a lock and the end write it again
    a = App(data)
    a.unlock(SECOND)
    os.remove(f)
    a.click("Lock")
    a.until(lambda s: s["screen"] == "Unlock", "the lock")
    check("its file deleted while it was open: back at the lock", os.path.exists(f))
    s = a.unlock(SECOND)
    os.remove(f)
    a.end()
    a = App(data)
    s = a.unlock(SECOND) if a.state()["screen"] == "Unlock" else a.state()
    check("and when it quits, with everything in it", s["screen"] == "Main" and titles(s) == ["Bank", "Mail", "Shop"], s["screen"])
    a.end()
    shutil.copyfile(os.path.join(data, "vault.ppw"), os.path.join(data, "good.ppw"))

    # the file is damaged: the newest automatic copy is offered, and what was there is kept aside
    f = os.path.join(data, "vault.ppw")
    b = bytearray(open(f, "rb").read())
    b[-40] ^= 1
    open(f, "wb").write(b)
    a = App(data)
    s = a.unlock(SECOND)
    check("a damaged vault is not opened, a copy is offered", s["screen"] == "Unlock" and s["offer_copy"], (s["error"], s["offer_copy"]))
    if s["offer_copy"]:
        a.click("UseCopy")
        s = a.unlock(SECOND)
        check("the copy opens with the new master password", s["screen"] == "Main", s["error"])
        check("the damaged file is kept", any(x.startswith("vault-damaged") for x in os.listdir(data)), os.listdir(data))
    a.end()


def the_form():
    """What is being typed is not lost: Esc, a lock, Windows signing out."""
    data = os.path.join(T, "form")
    a = App(data)
    a.create()
    ask = lambda: a.click("New") or a.click("NewKind(Login)")
    ask()
    a.key(0x1B)
    check("Esc closes a form with nothing typed at once", a.state()["form"] is None)
    ask()
    a.fill("Title", "Half")
    a.fill("User", "me")
    a.key(0x1B)
    s = a.state()
    check("Esc once: what was typed stays, and it is said", s["form"] and s["form"]["title"] == "Half" and s["toast"], (s["form"], s["toast"]))
    a.shot("esc")
    a.fill("User", "me2")
    a.key(0x1B)
    check("typing again: Esc asks again", a.state()["form"] is not None)
    a.key(0x1B)
    check("Esc twice: gone", a.state()["form"] is None)

    # signing out with the form open
    ask()
    a.fill("Title", "Typed before the restart")
    a.fill("Pass", "kept-secret-77")
    a.session_ends()
    f = os.path.join(data, "form.bin")
    check("the form is on the disk, sealed", os.path.exists(f) and b"kept" not in open(f, "rb").read() and b"restart" not in open(f, "rb").read())
    a = App(data)
    s = a.unlock("not this one")
    check("a wrong password does not lose it", s["screen"] == "Unlock" and os.path.exists(f))
    s = a.unlock()
    check("it comes back at the unlock", s["form"] and s["form"]["title"] == "Typed before the restart" and s["form"]["password_len"] == 14 and s["form"]["touched"], s["form"])
    check("and its file is gone", not os.path.exists(f))
    # signing out while the vault is locked with a form set aside
    a.click("Lock")
    a.until(lambda s: s["screen"] == "Unlock", "the lock")
    a.session_ends()
    a = App(data)
    s = a.unlock()
    check("also when the vault was locked first", s["form"] and s["form"]["title"] == "Typed before the restart", s["form"])
    a.click("Save")
    s = a.until(lambda s: s["form"] is None, "saved at last")
    check("and is saved", titles(s) == ["Typed before the restart"], titles(s))
    a.session_ends()
    check("nothing being typed: no file", not os.path.exists(f))
    a = App(data)
    s = a.unlock()
    check("no form comes back", s["form"] is None and len(s["entries"]) == 1)
    a.end()


def moving():
    """In from a CSV file, out to one, and in again elsewhere."""
    data, out = os.path.join(T, "csv"), os.path.join(T, "out.csv")
    a = App(data, PLUME_TEST_SAVE=out)
    a.create()
    f = os.path.join(T, "excel.csv")
    open(f, "w", encoding="cp1252", newline="").write('name;url;username;password;note\r\nCafé;https://a.test;me;"p;w,1";n\r\nMail;https://m.test;me;x"y;\r\n')
    a.cmd("import", path=f)
    s = a.state()
    check("a CSV file saved again by Excel comes in", titles(s) == ["Café", "Mail"], (titles(s), s["toast"]))
    a.cmd("import", path=f)
    check("the same file twice adds nothing", len(a.state()["entries"]) == 2)
    a.click("Nav(Settings)")
    a.shot("settings")
    a.cmd("scroll", y=420)
    a.shot("settings-data")
    a.click('Action("csv")')
    a.shot("export")
    a.click("ModalOk")
    check("no master password: nothing is written", a.state()["modal"] == "ExportCsv" and not os.path.exists(out))
    a.fill("ModalA", "not this one")
    a.click("ModalOk")
    s = a.until(lambda s: s["modal_error"], "the refusal")
    check("a wrong master password writes nothing", s["modal"] == "ExportCsv" and not os.path.exists(out), s["modal"])
    a.shot("export-wrong")
    a.fill("ModalA", MASTER)
    a.click("ModalOk")
    s = a.until(lambda s: s["modal"] is None and s["toast"] and os.path.exists(out), "the file")
    a.shot("exported")
    rows = list(csv.DictReader(open(out, encoding="utf-8", newline="")))
    got = [(r["name"], r["url"], r["username"], r["password"], r["note"]) for r in rows]
    check("the file has every item as it is", got == [("Café", "https://a.test", "me", "p;w,1", "n"), ("Mail", "https://m.test", "me", 'x"y', "")], got)
    a.end()
    # never over the vault
    vault = os.path.join(data, "vault.ppw")
    before = open(vault, "rb").read()
    a = App(data, PLUME_TEST_SAVE=vault)
    a.unlock()
    a.click("Nav(Settings)")
    a.cmd("scroll", y=420)
    a.click('Action("csv")')
    a.fill("ModalA", MASTER)
    a.click("ModalOk")
    a.until(lambda s: s["modal"] is None and s["toast"], "the answer")
    check("the vault's own file is never written over", open(vault, "rb").read() == before, a.state()["toast"])
    a.end()


def typing():
    """Auto-type: the list, then the window it goes to; one that Windows protects is said."""
    data, log = os.path.join(T, "type"), os.path.join(T, "typed.txt")
    a = App(data)
    a.create()
    a.login("Shop", "me@s.test", "secret-77", "https://shop.test/login")
    a.cmd("hotkey", title="Shop - Plume Web")
    s = a.state()
    check("the shortcut lists the login, types nothing by itself", s["pick"] and s["pick"]["n"] == 1 and not os.path.exists(log), s["pick"])
    a.key(0x0D)
    s = a.until(lambda s: "autotype done" in s["log"], "the typing")
    check("Enter types user name, Tab, password", "text:9 key:tab text:9" in open(log).read(), open(log).read())
    a.end()
    os.remove(log)
    a = App(data, PLUME_PASSWORDS_FAKE_ADMIN="1")
    a.unlock()
    a.cmd("hotkey", title="Shop - Plume Web")
    a.key(0x0D)
    s = a.until(lambda s: s["toast"], "the answer")
    check("a window run as administrator: said, and nothing is typed", "administrator" in s["toast"] and not os.path.exists(log) and s["pick"] is None, s["toast"])
    a.shot("admin")
    a.end()


def the_bar():
    """The bar of the time left under a 2FA code glides, only while it is seen, and stops at once otherwise."""
    data, series = os.path.join(T, "bar"), os.path.join(PICS, "bar")
    shutil.rmtree(series, ignore_errors=True)
    os.makedirs(series)
    a = App(data, PLUME_UI_MOTION="1")
    a.create()
    a.login("Shop", "me", "secret-77", "https://shop.test", KEY)
    a.login("Mail", "me", "secret-78", "https://mail.test")
    s = a.state()
    check("an item without a code: nothing glides", s["gliding"] is None, s["gliding"])
    a.select("Shop")
    s = a.until(lambda s: s["gliding"], "the glide")
    check("a code on the screen: 15 to 30 images a second", 31 <= s["gliding"] <= 62, s["gliding"])
    a.shot("code")
    # one whole code and the start of the next (31 s), each image in the series
    a.cmd("series", folder=series.replace("\\", "/"), n=520)
    time.sleep(32)
    a.cmd("series", folder=series.replace("\\", "/"), n=0)
    time.sleep(1.5)
    files = sorted(f for f in os.listdir(series) if f.endswith(".bmp"))
    marks = []
    for f in files:
        w, h, px = bmp(os.path.join(series, f))
        scale = w / 210.0
        # the row through the middle of the bar: how much of it is not the grey of its bottom
        y = int((9 + 2) * scale)
        line = [struct.unpack("BBB", px[(y * w + x) * 4 : (y * w + x) * 4 + 3]) for x in range(w)]
        x0, x1 = int(round(4 * scale)), int(round(164 * scale))
        full = line[x0 + 2]
        empty = (54, 54, 54)
        marks.append((int(f.split("-")[1]), line, x0, x1, scale, full))
    # the grey of the empty bar: at its right end when half of it is gone
    late = [m for m in marks if m[0] % 30000 > 15000]
    x0, x1, scale = marks[0][2:5]
    grey = late[0][1][x1 - 4]
    out = []
    for ms, line, x0, x1, scale, full in marks:
        far = sum(abs(a - b) for a, b in zip(full, grey))
        part = [sum(abs(a - b) for a, b in zip(line[x], grey)) / far if far > 30 else 0 for x in range(x0 + 2, x1 - 2)]
        out.append((ms, 2 + sum(min(1, v) for v in part), full))
    steps = [(b[0] - a_[0], a_[1] - b[1]) for a_, b in zip(out, out[1:]) if a_[0] // 30000 == b[0] // 30000 and 3 < b[1] < (x1 - x0) - 6]
    if not steps:
        check("steps to look at", False, out[:3])
        return a.end()
    gaps = sorted(s[0] for s in steps)
    big = max(s[1] for s in steps)
    print(f"  {len(files)} images in {(out[-1][0] - out[0][0]) / 1000:.1f} s at scale {scale:.2f}; between two: {gaps[len(gaps) // 2]} ms (at most {gaps[-1]}); steps: {sum(s[1] for s in steps) / len(steps):.2f} px on average, {big:.2f} at most")
    # (a PC busy with something else gives an image late: the bar is then where the clock says, further than a pixel)
    on_time = [s for s in steps if s[0] <= 130]
    check("each step is under one pixel", max(s[1] for s in on_time) < 1.0, sorted(on_time, key=lambda s: -s[1])[:5])
    check("nearly every image is on time", len(on_time) >= 0.97 * len(steps), (len(on_time), len(steps)))
    off = max(abs(s[1] - s[0] * (x1 - x0) / 30000) for s in steps)
    check("the bar is always where the clock says", off < 0.5, off)
    check("it never goes back up", min(s[1] for s in steps) > -0.35, min(s[1] for s in steps))
    colours = [full for ms, _, full in out if 23500 < ms % 30000 < 25500]
    jump = max((max(abs(p - q) for p, q in zip(c, d)) for c, d in zip(colours, colours[1:])), default=999)
    check("the colour fades to orange, no jump", len(set(colours)) > 8 and jump < 40, (len(set(colours)), jump))
    # hidden behind something else, or another item: it stops
    a.select("Mail")
    check("another item: it stops at once", a.state()["gliding"] is None)
    a.select("Shop")
    a.until(lambda s: s["gliding"], "the glide again")
    u = ctypes.WinDLL("user32")
    hwnd = ctypes.c_void_p(a.state()["hwnd"])
    u.ShowWindow(hwnd, 6)
    time.sleep(1.5)
    p0 = a.state()["paints"]
    s = a.state()
    check("minimized: it stops", s["gliding"] is None, s["gliding"])
    u.ShowWindow(hwnd, 4)
    a.until(lambda s: s["gliding"], "the glide once the window is back")
    # another window over the bar
    u.CreateWindowExW.restype = ctypes.c_void_p
    over = ctypes.c_void_p(u.CreateWindowExW(8, "STATIC", None, 0x90000000, 0, 0, 5000, 5000, None, None, None, None))
    time.sleep(1.5)
    check("covered by another window: it stops", a.state()["gliding"] is None, a.state()["gliding"])
    u.DestroyWindow(over)
    a.until(lambda s: s["gliding"], "the glide once uncovered")
    a.click("Lock")
    check("locked: it stops", a.until(lambda s: s["screen"] == "Unlock", "the lock")["gliding"] is None)
    a.end()
    # no animations in Windows: once a second, on the second
    a = App(data)
    a.unlock()
    a.select("Shop")
    time.sleep(0.3)
    p0 = a.state()["paints"]
    time.sleep(4)
    p1 = a.state()["paints"]
    check("without animations: an image a second for the bar", p1 - p0 <= 12, p1 - p0)
    a.end()


for part in [the_vault, the_form, moving, typing, the_bar]:
    if len(sys.argv) > 3 and part.__name__ not in sys.argv[3:]:
        continue
    print("--", part.__name__, flush=True)
    part()
print(f"{n - len(bad)} of {n} checks passed" + ("" if not bad else "; FAILED: " + "; ".join(bad)))
shutil.rmtree(T, ignore_errors=True)
sys.exit(1 if bad else 0)
