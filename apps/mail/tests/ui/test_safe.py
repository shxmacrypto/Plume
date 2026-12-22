"""What Plume Mail does when something goes wrong, against the fake mail server: nothing is lost, nothing is sent twice, and
what happened is said. Then several messages at once with Undo, older messages, notices of new mail, the icon near the
clock, and starts while the window closes.

Run (after `cargo build --profile fast -p plume-mail --features test-hook`): python test_safe.py [part...]
Parts: send, accounts, many, older, notices, handover, starts. MAIL_SHOTS: a folder for pictures.
"""
import ctypes, random
from ctypes import wintypes
from mail import *
from fake_server import FakeMail, Mailbox

PARTS = sys.argv[1:] or ["send", "accounts", "many", "older", "notices", "handover", "starts"]
check = Checks()
K32 = ctypes.WinDLL("kernel32", use_last_error=True)
K32.CreateFileW.restype = wintypes.HANDLE
K32.CreateFileW.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p, wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE]
K32.CloseHandle.argtypes = [wintypes.HANDLE]


def raw(k, who="Ann", text="Text"):
    return "From: %s <%s@example.test>\nTo: sam@example.test\nSubject: Message %d\nDate: Tue, %d Nov 2026 %02d:%02d:00 +0000\nMessage-ID: <n%d@example.test>\n\n%s %d\n" % (
        who, who.lower(), k, 1 + k // 1440, k // 60 % 24, k % 60, k, text, k)


def idle(s):
    return all(a["idle"] for a in s["accounts"])


def subjects(box):
    return [next(l[9:] for l in m.raw.decode().split("\r\n") if l.startswith("Subject: ")) for m in box.messages]


def write(x, subject, to="ann@example.test"):
    x.click("New")
    x.wait(lambda s: s["sheet"] and s["sheet"]["kind"] == "compose", what="new message")
    x.edit(to); x.field(2, subject); x.field(3, "Text of " + subject)
    x.click("SheetOk")


def end(x):
    x.close()
    check("no crash was noted (%s)" % os.path.basename(x.profile), x.crashed() == "", x.crashed())


if "send" in PARTS:
    server = FakeMail(idle=False)
    server.box["INBOX"].add(raw(1))
    x = Mail(port=47891, profile="prof-send")
    try:
        x.add_account(server, 1)
        server.drop_on_send = True
        write(x, "Dropped")
        s = x.wait(lambda s: s["sheet"] is None and idle(s) and len(server.sent) == 1 and server.box["Sent"].messages, timeout=40, what="copy in Sent")
        check("the incoming server hung up during the send: the copy is in Sent, once, and it left once", subjects(server.box["Sent"]) == ["Dropped"] and len(server.sent) == 1, subjects(server.box["Sent"]))
        server.drop_on_send, server.append_refuses = False, "[OVERQUOTA] mailbox full"
        write(x, "No room")
        s = x.wait(lambda s: s["toast"] and "copy" in s["toast"], timeout=40, what="no copy")
        check("no copy could be kept: it is said, with the reason, and it is not sent again", len(server.sent) == 2 and "mailbox full" in s["toast"] and s["sheet"] is None, s["toast"])
        server.append_refuses, server.cut_at_end = None, True
        write(x, "Doubt")
        s = x.wait(lambda s: s["sheet"] and s["sheet"]["error"], timeout=40, what="doubt")
        check("cut before the last answer: it may have been sent, and it is said so", s["sheet"]["doubt"] and "may have been sent" in s["sheet"]["error"] and len(server.sent) == 3, s["sheet"])
        time.sleep(3)
        check("it is not sent again by itself", len(server.sent) == 3)
        x.cmd("end_session")   # as when Windows goes down
    finally:
        x.p.kill(); x.p.wait()
    server.cut_at_end = False
    x = Mail(port=47892, profile="prof-send", fresh=False)
    try:
        s = x.wait(lambda s: s["sheet"], what="message back")
        check("at the next start the message is back, with the doubt about it", s["sheet"]["fields"][2] == "Doubt" and s["sheet"]["doubt"] and s["sheet"]["error"], s["sheet"])
        server.late = 26.0
        x.click("SheetOk")
        x.wait(lambda s: s["sheet"]["sending"], what="sending")
        time.sleep(1)
        x.cmd("close")
        t0 = time.time()
        x.p.wait(timeout=90)
        check("a server slow to give its last answer is waited for by the closed window", time.time() - t0 > 22 and subjects(server.box["Sent"])[-1] == "Doubt", (time.time() - t0, subjects(server.box["Sent"])))
        check("and nothing of it stays on this PC", not [d for d in os.listdir(x.profile) if d.startswith("unsent")], os.listdir(x.profile))
        server.late = 0.0
    finally:
        end(x)
    server.stop()

if "accounts" in PARTS:
    server = FakeMail(idle=False)
    server.box["INBOX"].add(raw(1))
    x = Mail(port=47893, profile="prof-acc")
    try:
        x.add_account(server, 1)
    finally:
        x.close()
    path = os.path.join(x.profile, "accounts.json")
    before = open(path, "rb").read()
    held = K32.CreateFileW(path, 0x80000000, 0, None, 3, 0, None)   # nobody else can open it, as an antivirus or a backup does
    x = Mail(port=47894, profile="prof-acc", fresh=False)
    try:
        time.sleep(1)
        s = x.state()
        check("a held accounts file is not taken for no account", s["no_accounts"] and s["sheet"] is None and s["accounts"] == [], (s["no_accounts"], s["sheet"]))
        if os.environ.get("MAIL_SHOTS"):
            x.shot("mail-accounts-held")
        x.click("AddAccount")
        check("and no account can be written over it", x.state()["sheet"] is None and "still on this PC" in (x.state()["toast"] or ""), x.state()["toast"])
        K32.CloseHandle(held)
        s = x.wait(lambda s: s["accounts"], timeout=20, what="accounts read at last")
        check("once it is free the accounts are there", [a["email"] for a in s["accounts"]] == ["sam@example.test"] and not s["no_accounts"])
        check("the file has not changed", open(path, "rb").read() == before)
        # the same for writing: a signature while the file is held
        x.wait(idle)
        held = K32.CreateFileW(path, 0x80000000, 1, None, 3, 0, None)
        x.cmd("page", page="settings"); time.sleep(0.1); x.click("AccountSign(0)")
        x.wait(lambda s: s["sheet"] and s["sheet"]["kind"] == "signature"); x.edit("Sam S."); x.click("SheetOk")
        s = x.state()
        check("a signature that could not be written is not said to be saved", "Not saved" in (s["toast"] or ""), s["toast"])
        K32.CloseHandle(held)
        t0 = time.time()
        while b"Sam S." not in open(path, "rb").read() and time.time() - t0 < 15:
            time.sleep(0.3)
        check("it is written once the file is free", b"Sam S." in open(path, "rb").read())
    finally:
        end(x)
        server.stop()

if "many" in PARTS:
    server = FakeMail(idle=False)
    server.box["Archive"] = Mailbox("\\Archive")
    for k in range(1, 9):
        server.box["INBOX"].add(raw(k), {"\\Seen"} if k % 2 else ())
    x = Mail(port=47895, profile="prof-many", undo_move=10)   # (a picture takes a few seconds)
    inbox, trash, archive = server.box["INBOX"], server.box["Trash"], server.box["Archive"]
    uids = lambda s: [m["uid"] for m in s["messages"]]
    try:
        s = x.add_account(server, 8)
        x.click("Row(1)"); x.wait(lambda s: s["reading"] and not s["reading"]["loading"])
        x.click("Row(3)", ctrl=True)
        s = x.state()
        check("Ctrl+click adds a message to the one chosen", s["picked"] == [5, 7] and s["reading"] is None, s["picked"])
        x.click("Row(5)", shift=True)
        s = x.state()
        check("Shift+click takes all of them up to there", s["picked"] == [3, 4, 5], s["picked"])
        x.key(VK["DOWN"], shift=True)
        check("Shift with an arrow takes one more", x.state()["picked"] == [2, 3, 4, 5], x.state()["picked"])
        if os.environ.get("MAIL_SHOTS"):
            x.shot("mail-picked")
        x.key(VK["DELETE"])
        s = x.wait(lambda s: s["rows"] == 4)
        check("Delete takes them all out of the list at once, with Undo", uids(s) == [8, 7, 6, 1] and s["undoable"] and len(inbox.messages) == 8, (uids(s), s["undoable"]))
        check("unread messages are counted without them", s["accounts"][0]["unread"]["INBOX"] == 2, s["accounts"][0]["unread"])
        time.sleep(0.2)
        if os.environ.get("MAIL_SHOTS"):
            x.shot("mail-undo")
        x.click("UndoMove")
        s = x.wait(lambda s: s["rows"] == 8)
        time.sleep(11)
        check("Undo brings them back, and the server never heard of it", len(inbox.messages) == 8 and not trash.messages and x.state()["rows"] == 8)
        x.click("Row(0)"); x.click("Row(1)", shift=True); x.key(VK["DELETE"]); x.wait(lambda s: s["rows"] == 6)
        s = x.wait(lambda s: len(trash.messages) == 2 and not s["leaving"], timeout=40, what="moved for good")
        check("without Undo they go to the trash", s["rows"] == 6 and len(inbox.messages) == 6 and s["undoable"] is None)
        x.key(VK["F5"]); s = x.wait(idle); time.sleep(0.5)
        check("and do not come back with the next check", x.state()["rows"] == 6)
        x.key(ord("A"), ctrl=True)
        check("Ctrl+A chooses the whole list", len(x.state()["picked"]) == 6)
        x.click("Unread"); x.wait(lambda s: all(m["seen"] for m in s["messages"]))
        time.sleep(0.6)
        check("read or unread, for all of them", all("\\Seen" in m.flags for m in inbox.messages), [m.flags for m in inbox.messages])
        x.key(VK["ESC"])
        s = x.state()
        check("Esc lets them go", s["picked"] == [] and s["sel"] is None, s["picked"])
        # Ctrl+Z, and a server that refuses
        x.click("Row(0)"); x.wait(lambda s: s["reading"] and not s["reading"]["loading"]); x.click("Archive"); x.wait(lambda s: s["rows"] == 5)
        x.key(ord("Z"), ctrl=True)
        check("Ctrl+Z too", x.wait(lambda s: s["rows"] == 6)["sel"] == 6, x.state()["sel"])
        del server.box["Archive"]
        x.click("Archive"); x.wait(lambda s: s["rows"] == 5)
        s = x.wait(lambda s: s["rows"] == 6, timeout=20, what="message still there")
        check("the server refused to move it: it is in the list again", len(inbox.messages) == 6 and s["leaving"] == [], s["leaving"])
        server.box["Archive"] = archive
        # the window closed before the delay
        x.wait(idle)
        x.click("Row(0)"); x.wait(lambda s: s["reading"] and not s["reading"]["loading"]); x.click("Archive"); x.wait(lambda s: s["rows"] == 5)
        x.cmd("close"); x.p.wait(timeout=30)
        check("the window closed meanwhile does it before it goes", len(archive.messages) == 1 and len(inbox.messages) == 5, (len(archive.messages), len(inbox.messages)))
    finally:
        end(x)
        server.stop()

if "older" in PARTS:
    server = FakeMail(idle=False)
    for k in range(1, 631):
        server.box["INBOX"].add(raw(k, text="needle" if k in (5, 9) else "Text"), {"\\Seen"} if k != 5 else ())
    x = Mail(port=47896, profile="prof-older")
    try:
        s = x.add_account(server)
        s = x.wait(lambda s: s["rows"] == 500, timeout=60, what="500 messages")
        check("the newest 500 are listed, and it is known that there are more", s["older"] == 130, s["older"])
        # a search finds one further down, unread; it is read, and the list is checked meanwhile
        x.click("Search"); x.edit("needle")
        s = x.wait(lambda s: s["found"] and s["rows"] == 2, timeout=30, what="found further down")
        x.click("Row(1)")
        s = x.wait(lambda s: s["reading"] and not s["reading"]["loading"] and s["reading"]["uid"] == 5, what="old message read")
        x.key(VK["F5"]); time.sleep(0.3); x.wait(idle); time.sleep(0.5)
        s = x.state()
        check("a check of the folder does not close it, nor empty the search", s["reading"] and s["reading"]["uid"] == 5 and s["rows"] == 2, (s["rows"], s["reading"] and s["reading"]["uid"]))
        check("it is marked as read, here and on the server", s["messages"][1]["seen"] and "\\Seen" in server.box["INBOX"].messages[4].flags, (s["messages"][1], server.box["INBOX"].messages[4].flags))
        x.click("SearchClear")
        s = x.wait(lambda s: s["filter"] == "", what="search over")
        check("the search over, the message being read stays", s["rows"] == 501 and s["reading"]["uid"] == 5, s["rows"])
        x.click("Row(0)"); time.sleep(0.2); x.key(VK["END"]); time.sleep(0.5)
        if os.environ.get("MAIL_SHOTS"):
            x.wheel("List", -400); x.shot("mail-older")
        x.wheel("List", -400); time.sleep(0.3)
        x.click("Older")
        s = x.wait(lambda s: s["rows"] == 630, timeout=60, what="older ones")
        check("Show older messages lists the others", s["older"] == 0 and "Older" not in [h["id"] for h in x.cmd("hits")], s["older"])
    finally:
        end(x)
        server.stop()

if "notices" in PARTS:
    server = FakeMail(idle=True)
    server.box["INBOX"].add(raw(1))
    x = Mail(port=47897, profile="prof-notices")
    try:
        x.add_account(server, 1)
        x.cmd("active", on=False)
        check("the first list of an account is no news", x.state()["told"] == [], x.state()["told"])
        time.sleep(1.5)
        server.deliver(raw(2, "Bob"))
        s = x.wait(lambda s: s["told"], timeout=20, what="a notice")
        check("a message comes in: who and what", s["told"] == [["Bob", "Message 2"]] and s["icon"], s["told"])
        server.deliver(raw(3, "Bob"), flags={"\\Seen"}); server.deliver(raw(4, "Sam"))
        x.wait(lambda s: s["rows"] == 4, timeout=20); time.sleep(0.5)
        check("nothing for one read elsewhere or written by oneself", len(x.state()["told"]) == 1, x.state()["told"])
        x.cmd("notice")
        s = x.wait(lambda s: s["reading"] and not s["reading"]["loading"], what="message of the notice")
        check("a click opens it, and the icon goes away", s["reading"]["uid"] == 2 and not s["icon"], (s["reading"]["uid"], s["icon"]))
        x.cmd("page", page="settings"); time.sleep(0.1); x.click('Toggle("notice_names")'); x.click('Toggle("tray")')
        x.cmd("page", page="mail"); time.sleep(0.1)
        server.deliver(raw(5, "Bob"))
        s = x.wait(lambda s: len(s["told"]) == 2, timeout=20, what="a second notice")
        check("without names: only that there is one, and where", s["told"][1] == ["New message", "sam@example.test"], s["told"])
        x.cmd("active", on=True); time.sleep(0.2); server.deliver(raw(6, "Bob")); x.wait(lambda s: s["rows"] == 6, timeout=20); time.sleep(0.3)
        check("nothing while the window is in front", len(x.state()["told"]) == 2, x.state()["told"])
        # kept near the clock: closing hides it, mail still comes, another start shows it again
        x.cmd("close"); time.sleep(1)
        s = x.state()
        check("set to keep running, closing the window hides it", not s["shown_window"] and s["icon"] and x.p.poll() is None, s["shown_window"])
        server.deliver(raw(7, "Bob"))
        s = x.wait(lambda s: len(s["told"]) == 3, timeout=20, what="notice while hidden")
        check("mail still comes in", s["rows"] == 7, s["rows"])
        env = dict(os.environ, PLUME_MAIL_NOACTIVATE="1", PLUME_MAIL_PROFILE=x.profile, PLUME_MAIL_TEST_PORT="47990")
        q = subprocess.Popen([EXE], env=env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        check("another start hands over", q.wait(timeout=20) == 0)
        s = x.wait(lambda s: s["shown_window"], what="window back")
        check("and the window is back", True)
        x.cmd("quit"); x.p.wait(timeout=20)
        check("Quit ends it", x.p.returncode == 0, x.p.returncode)
    finally:
        end(x)
        server.stop()

if "handover" in PARTS:
    # another start hands over to a window that has been asked to close and has not read it yet: it must answer no
    # (a yes would end both), and a window that stays must answer yes
    class CopyData(ctypes.Structure):
        _fields_ = [("kind", ctypes.c_size_t), ("size", wintypes.DWORD), ("text", ctypes.c_char_p)]
    U32 = ctypes.WinDLL("user32", use_last_error=True)
    EACH = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    U32.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
    U32.IsWindowVisible.argtypes = [wintypes.HWND]
    U32.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
    U32.SendMessageTimeoutW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, ctypes.c_void_p, wintypes.UINT, wintypes.UINT, ctypes.POINTER(ctypes.c_size_t)]
    WM_CLOSE, WM_COPYDATA = 0x10, 0x4A

    def window_of(pid):
        found = []
        def each(h, _):
            p = wintypes.DWORD()
            U32.GetWindowThreadProcessId(h, ctypes.byref(p))
            if p.value == pid and U32.IsWindowVisible(h):
                found.append(h)
            return True
        U32.EnumWindows(EACH(each), 0)
        return found[0]

    def hand_over(h):
        data, answer = CopyData(0x504C464D, 4, b"open"), ctypes.c_size_t(0)
        U32.SendMessageTimeoutW(h, WM_COPYDATA, 0, ctypes.byref(data), 2, 5000, ctypes.byref(answer))
        return answer.value == 1

    stayed, wrong = 0, []
    for k in range(int(os.environ.get("MAIL_ROUNDS") or 30)):
        x = Mail(port=47899, profile="prof-handover")
        h = window_of(x.p.pid)
        stayed += hand_over(h)
        time.sleep(0.05)
        U32.PostMessageW(h, WM_CLOSE, 0, 0)
        yes = hand_over(h)
        try:
            x.p.wait(timeout=20)
        except subprocess.TimeoutExpired:
            pass
        if yes and x.p.poll() is not None:
            wrong.append((k, x.p.returncode))
        end(x)
    check("a window that stays takes the start over", stayed == k + 1, stayed)
    check("one asked to close never says yes and then goes", not wrong, wrong)

if "starts" in PARTS:
    # a start at the moment the window closes: there is a window in the end, and soon; unless the window had already taken
    # the start over when it was asked to close (it was shown, then closed: nothing is missing)
    port = 47898 + int(os.environ.get("MAIL_PORT_SHIFT") or 0)
    prof = os.path.join(OUT, "prof-starts")
    shutil.rmtree(prof, ignore_errors=True)
    random.seed(7)

    def launch(p):
        env = dict(os.environ, PLUME_MAIL_NOACTIVATE="1", PLUME_MAIL_PROFILE=prof, PLUME_MAIL_TEST_PORT=str(p), PLUME_SUITE_LANG="en", PLUME_CRASH_LOG=os.path.join(OUT, "starts-crash.log"))
        return subprocess.Popen([EXE], env=env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, creationflags=0x04000000)

    def reach(p, proc, most=20.0):
        until = time.time() + most
        while time.time() < until:
            try:
                s = socket.create_connection(("127.0.0.1", p), timeout=5)
                f = s.makefile("rw", encoding="utf-8", newline="\n")
                return s, f
            except OSError:
                if proc.poll() is not None:
                    return None
                time.sleep(0.005)
        return None

    def ask(c, **kw):
        c[1].write(json.dumps(kw) + "\n"); c[1].flush()
        return json.loads(c[1].readline() or "{}")

    rounds, lost, slow, kept, before = int(os.environ.get("MAIL_ROUNDS") or 100), [], 0.0, 0, 0
    old = launch(port); link = reach(port, old)
    try:
        for k in range(rounds):
            other = port + 1 + k % 2
            new = None
            wait = random.random() * 0.12
            served = ask(link, cmd="state").get("served", 0)
            taken = False
            if k % 3 == 0:   # the start first
                new = launch(other); time.sleep(wait)
            try:
                taken = ask(link, cmd="close").get("served", 0) > served
            except (OSError, ValueError):
                pass
            if new is None:
                time.sleep(wait / 4); new = launch(other)
            t0 = time.time()
            if taken:
                before += 1
                new.wait(timeout=20)
                try:
                    old.wait(timeout=5)
                    old = launch(port); link = reach(port, old)
                except subprocess.TimeoutExpired:   # (in the same instant: it stays)
                    pass
                continue
            got = reach(other, new)
            if got:
                old.wait(timeout=20)
                old, link, port = new, got, other
            elif old.poll() is None:   # it took the other start over and stays
                time.sleep(0.5)
                if old.poll() is None and ask(link, cmd="state").get("shown_window"):
                    kept += 1
                else:
                    lost.append(k)
            else:
                lost.append(k)
            slow = max(slow, time.time() - t0)
            if lost and lost[-1] == k:
                old = launch(port); link = reach(port, old)
        check("%d starts while the window closes: a window each time (the slowest %.1f s; %d times the former one; %d starts served before the close)" % (rounds, slow, kept, before), not lost, lost)
    finally:
        for p in (old, new):
            if p.poll() is None:
                p.kill()

check.done()
