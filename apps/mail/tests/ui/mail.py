"""Drives a test build of Plume Mail through its test hook (JSON lines on 127.0.0.1).

Build first:  cargo build --profile fast -p plume-mail --features test-hook
The window opens without taking the focus; nothing touches the mouse, the keyboard, or the real profile:
the test profile lives under target/mail-ui, and its passwords stay there (never in Windows' Credential Manager).
"""
import json, os, shutil, socket, subprocess, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", "..", ".."))
EXE = os.environ.get("MAIL_EXE") or os.path.join(ROOT, "target", "fast", "plume-mail.exe")
CAP = os.path.join(ROOT, "apps", "fex", "tests", "ui", "capture.ps1")
OUT = os.environ.get("MAIL_OUT") or os.path.join(ROOT, "target", "mail-ui")
os.makedirs(OUT, exist_ok=True)


class Mail:
    def __init__(self, port=47841, profile="prof-mail", fresh=True, env=None, undo_send=0, undo_move=0, settings=None):
        """`undo_send`: seconds a sent message waits before it leaves (0: at once, as most scripts want; None: the app's own).
        `undo_move`: the same for messages deleted or moved. `settings`: others, for a fresh profile."""
        # MAIL_PORT_SHIFT moves every test port (several test runs on one PC)
        port += int(os.environ.get("MAIL_PORT_SHIFT") or 0)
        prof = os.path.join(OUT, profile)
        if fresh and os.path.isdir(prof):
            shutil.rmtree(prof, ignore_errors=True)
        self.profile = prof
        if fresh and undo_send is not None:
            os.makedirs(prof, exist_ok=True)
            with open(os.path.join(prof, "settings.json"), "w") as f:
                json.dump(dict({"undo_send": undo_send, "undo_move": undo_move}, **(settings or {})), f)
        e = dict(os.environ)
        e.update({"PLUME_MAIL_NOACTIVATE": "1", "PLUME_MAIL_TEST_PORT": str(port), "PLUME_MAIL_PROFILE": prof, "PLUME_MAIL_TEST_SECURITY": "plain", "PLUME_SUITE_LANG": "en", "PLUME_SUITE_THEME": "dark",
                  "PLUME_CRASH_LOG": os.path.join(prof, "crash.log")})
        e.update(env or {})
        self.p = subprocess.Popen([EXE], env=e, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                  creationflags=0x04000000)   # (CREATE_DEFAULT_ERROR_MODE: a crash ends it, without a dialog box)
        deadline = time.time() + 60   # (a PC busy compiling opens a window slowly)
        while True:
            try:
                self.s = socket.create_connection(("127.0.0.1", port), timeout=20)
                break
            except OSError:
                if time.time() > deadline or self.p.poll() is not None:
                    code = self.p.poll()
                    self.p.kill()
                    raise RuntimeError("Plume Mail did not start (exit code %s)" % code)
                time.sleep(0.05)
        self.f = self.s.makefile("rw", encoding="utf-8", newline="\n")

    def cmd(self, name, **kw):
        kw["cmd"] = name
        self.f.write(json.dumps(kw) + "\n")
        self.f.flush()
        out = json.loads(self.f.readline())
        if isinstance(out, dict) and out.get("error"):
            raise RuntimeError("%s: %s" % (name, out["error"]))
        return out

    def state(self):
        return self.cmd("state")

    def wait(self, pred=None, timeout=15.0, what="ready"):
        end = time.time() + timeout
        while True:
            s = self.state()
            if pred is None or pred(s):
                return s
            if time.time() > end:
                raise RuntimeError("timeout waiting for %s; state: %s" % (what, json.dumps(s, ensure_ascii=False)[:900]))
            time.sleep(0.03)

    def click(self, id, **kw):
        # what has just changed can be clicked once it is painted, and once the veil of what has just closed is not
        def there():
            ids = [h["id"] for h in self.cmd("hits")]
            return id in ids and not any(v in ids[ids.index(id) + 1:] for v in ("SheetDim", "MenuDim"))
        end = time.time() + 2
        while not there() and time.time() < end:
            time.sleep(0.03)
        return self.cmd("mouse", type="click", id=id, **kw)

    def wheel(self, id, dy):
        return self.cmd("mouse", type="wheel", id=id, dy=dy)

    def key(self, vk, **kw):
        return self.cmd("key", vk=vk, **kw)

    def edit(self, text):
        return self.cmd("edit", text=text)

    def editkey(self, vk, **kw):
        return self.cmd("editkey", vk=vk, **kw)

    def field(self, i, text=None):
        """Opens a field of the dialog; with `text`, types it there."""
        self.cmd("field", i=i)
        if text is not None:
            self.edit(text)

    def resize(self, w, h):
        self.cmd("size", w=w, h=h)
        time.sleep(0.3)

    def menu(self, button, label):
        """Opens a menu with its button and picks the entry with this label. "More": the settings page, whose commands were
        a menu of that name before; the label is still the one of that menu."""
        if button == "More":
            return self.setting(label)
        self.click(button)
        items = self.wait(lambda s: s["menu"], what="menu")["menu"]
        time.sleep(0.1)
        self.click("Menu(%d)" % items.index(label))
        time.sleep(0.1)   # painted again: what is under the menu can be clicked
        return items

    def bring(self, id):
        """Scrolls the settings page until this control is in sight, like a person."""
        for _ in range(12):
            at = {h["id"]: h["rect"] for h in self.cmd("hits")}
            low = self.state()["lay"]["h"] - 40
            if id not in at or 60 <= at[id][1] and at[id][1] + at[id][3] <= low:
                return
            self.cmd("mouse", type="wheel", x=700, y=400, dy=-1 if at[id][1] > 60 else 1)
            time.sleep(0.15)

    def setting(self, label):
        """Does on the settings page what `label` says, then shows the mail again."""
        self.cmd("page", page="settings")
        time.sleep(0.1)
        emails = [a["email"] for a in self.state()["accounts"]]
        ids = {"Add an account…": "AddAccount", "Ajouter un compte…": "AddAccount", "Show one message per line": "Toggle(\"threads\")", "Group conversations": "Toggle(\"threads\")",
               "Theme: dark": "Choice(\"theme\", 1)", "Thème : sombre": "Choice(\"theme\", 1)", "Theme: light": "Choice(\"theme\", 2)", "Thème : clair": "Choice(\"theme\", 2)"}
        for b, email in enumerate(emails):
            ids.update({"Account settings: %s…" % email: "AccountEdit(%d)" % b, "Signature: %s…" % email: "AccountSign(%d)" % b, "Remove %s…" % email: "AccountRemove(%d)" % b})
        if label in ids:
            self.bring(ids[label])
            self.click(ids[label])
        else:   # a language, under its own name
            self.bring("LangMenu")
            self.click("LangMenu")
            items = self.wait(lambda s: s["menu"], what="languages")["menu"]
            time.sleep(0.1)
            self.click("Menu(%d)" % items.index(label))
        self.cmd("page", page="mail")
        time.sleep(0.1)   # painted again

    def shot(self, name):
        path = os.path.join(os.environ.get("MAIL_SHOTS") or OUT, name + ".png")
        time.sleep(0.3)
        subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", CAP, "-ProcId", str(self.p.pid), "-Out", path],
                       stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        return path

    def crashed(self):
        """What the program noted of a crash (nothing: "")."""
        try:
            with open(os.path.join(self.profile, "crash.log"), encoding="utf-8", errors="replace") as f:
                return f.read().strip()
        except OSError:
            return ""

    def add_account(self, server, rows=None):
        """The account dialog, filled in for a fake server; returns once the mail is listed."""
        self.wait(lambda s: s["sheet"], what="account dialog")
        self.field(0, "Sam"); self.field(1, "sam@example.test"); self.field(2, "pw-test")
        self.field(3, "127.0.0.1:%d" % server.imap_port); self.field(4, "127.0.0.1:%d" % server.smtp_port)
        self.click("SheetOk")
        return self.wait(lambda s: s["sheet"] is None and s["accounts"] and all(a["idle"] for a in s["accounts"]) and (rows is None or s["rows"] == rows), timeout=60, what="account added")

    def close(self):
        try:
            self.cmd("close")
        except Exception:
            pass
        try:
            self.p.wait(timeout=5)
        except subprocess.TimeoutExpired:
            self.p.kill()
        try:
            self.s.close()
        except OSError:
            pass


VK = dict(BACK=8, TAB=9, ENTER=13, ESC=27, SPACE=32, PGUP=33, PGDN=34, END=35, HOME=36, UP=38, DOWN=40, DELETE=46, F5=0x74)


class Checks:
    def __init__(self):
        self.passed, self.failed = 0, 0

    def __call__(self, label, cond, extra=""):
        if cond:
            self.passed += 1
        else:
            self.failed += 1
        line = "%s %s%s" % ("PASS" if cond else "FAIL", label, "" if cond else "   " + str(extra)[:700])
        print(line.encode(sys.stdout.encoding or "utf-8", "replace").decode(sys.stdout.encoding or "utf-8"))

    def done(self):
        print("ALL %d PASS" % self.passed if not self.failed else "SOME FAILED")
        sys.exit(1 if self.failed else 0)
