"""What Plume Mail does when something goes wrong, against the fake mail server: nothing is lost, nothing is sent twice, and
what happened is said. Then several messages at once with Undo, older messages, notices of new mail, the icon near the
clock, and starts while the window closes.

Run (after `cargo build --profile fast -p plume-mail --features test-hook`): python test_safe.py [part...]
Parts: send, remove, people, mailbox, focus, files, back, accounts, many, older, notices, handover, starts. MAIL_SHOTS: a
folder for pictures.
"""
import ctypes, random
from ctypes import wintypes
from mail import *
from fake_server import FakeMail, Mailbox

PARTS = sys.argv[1:] or ["send", "remove", "people", "mailbox", "focus", "files", "back", "accounts", "many", "older", "notices", "handover", "starts"]
check = Checks()
K32 = ctypes.WinDLL("kernel32", use_last_error=True)
K32.CreateFileW.restype = wintypes.HANDLE
K32.CreateFileW.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p, wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE]
K32.CloseHandle.argtypes = [wintypes.HANDLE]
U32 = ctypes.WinDLL("user32", use_last_error=True)
EACH = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
U32.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
U32.IsWindowVisible.argtypes = [wintypes.HWND]
U32.GetClassNameW.argtypes = [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int]
U32.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
U32.SendMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]


def class_of(h):
    name = ctypes.create_unicode_buffer(64)
    U32.GetClassNameW(h, name, 64)
    return name.value


def window_of(pid):
    found = []
    def each(h, _):
        p = wintypes.DWORD()
        U32.GetWindowThreadProcessId(h, ctypes.byref(p))
        # (Windows puts some of its own in the program, visible too)
        if p.value == pid and U32.IsWindowVisible(h) and class_of(h) == "PlumeWindow":
            found.append(h)
        return True
    U32.EnumWindows(EACH(each), 0)
    return found[0]


def held(path):
    """Nobody else can open this file until `K32.CloseHandle`, as with an antivirus or a backup."""
    return K32.CreateFileW(path, 0x80000000, 0, None, 3, 0, None)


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

def second(x, server, email="joe@example.test"):
    """A second account, from the settings page."""
    x.setting("Add an account…")
    x.wait(lambda s: s["sheet"], what="account dialog")
    x.field(0, "Joe"); x.field(1, email); x.field(2, "pw-test")
    x.field(3, "127.0.0.1:%d" % server.imap_port); x.field(4, "127.0.0.1:%d" % server.smtp_port)
    x.click("SheetOk")
    return x.wait(lambda s: s["sheet"] is None and len(s["accounts"]) == 2 and idle(s), timeout=60, what="second account")


def remove(x, email="sam@example.test"):
    x.setting("Remove %s…" % email)
    x.wait(lambda s: s["sheet"] and s["sheet"]["kind"] == "confirm", what="question")
    x.click("SheetOk")


def kept(x):
    """What this PC keeps: (the folders of accounts and of messages on their way, the passwords)."""
    folders = sorted(d for d in os.listdir(x.profile) if os.path.isdir(os.path.join(x.profile, d)))
    return folders, open(os.path.join(x.profile, "accounts.json"), encoding="utf-8").read()


if "remove" in PARTS:
    server, other = FakeMail(idle=False), FakeMail(user="joe@example.test", idle=False)
    server.box["INBOX"].add(raw(1))
    other.box["INBOX"].add(raw(2)); other.box["INBOX"].add(raw(3))
    x = Mail(port=47901, profile="prof-remove", undo_send=10)
    emails = lambda s: [a["email"] for a in s["accounts"]]
    try:
        x.add_account(server, 1)
        second(x, other)
        # refused: the message is given back, and the account is still there to send it
        server.smtp_refuses = True
        x.click("Folder(0, 0)"); x.wait(lambda s: s["cur"]["account"] == 0 and idle(s))
        write(x, "Refused")
        x.wait(lambda s: s["sheet"] is None and s["outgoing"], what="on its way")
        remove(x)
        s = x.wait(lambda s: s["sheet"] and s["sheet"]["kind"] == "compose", timeout=40, what="message back")
        check("a message refused after its account was removed comes back, with its account", s["sheet"]["fields"][2] == "Refused" and s["sheet"]["error"] and s["sheet"]["account"] == 0 and len(s["accounts"]) == 2 and not s["parting"], (s["sheet"], emails(s), s["parting"]))
        # a message of the second account is refused while the removal of the first one is asked: it keeps its own account
        x.click("SheetCancel"); x.wait(lambda s: s["sheet"] is None and server.box["Drafts"].messages and idle(s), what="kept as a draft")
        x.click("Folder(1, 0)"); x.wait(lambda s: s["cur"]["account"] == 1 and idle(s))
        other.smtp_refuses = True
        write(x, "Joe's")
        x.wait(lambda s: s["sheet"] is None and s["outgoing"], what="on its way")
        x.setting("Remove sam@example.test…")
        s = x.wait(lambda s: not s["outgoing"], timeout=40, what="refused")
        check("a message refused while a question is asked waits for the answer", s["sheet"]["kind"] == "confirm", s["sheet"])
        x.click("SheetOk")
        s = x.wait(lambda s: s["sheet"] and s["sheet"]["kind"] == "compose", what="message back")
        check("it comes back in its own account, though the places have changed", emails(s) == ["joe@example.test"] and s["sheet"]["account"] == 0 and s["sheet"]["fields"][2] == "Joe's" and s["sheet"]["error"], (emails(s), s["sheet"]))
        other.smtp_refuses = False
        x.click("SheetOk")
        x.wait(lambda s: not s["outgoing"] and s["sheet"] is None and other.sent and idle(s), timeout=40, what="sent at last")
        check("and leaves from it", other.sent[0][0].strip("<>") == "joe@example.test", other.sent[0][0])
        server.smtp_refuses = False
        end(x)
        other.sent[:] = []
        server.box["Drafts"].messages[:] = []
        other.box["Sent"].messages[:] = []
        x = Mail(port=47901, profile="prof-remove", undo_send=10)
        x.add_account(server, 1)
        second(x, other)
        x.click("Folder(0, 0)"); x.wait(lambda s: s["cur"]["account"] == 0 and idle(s))
        write(x, "Refused"); x.wait(lambda s: s["sheet"] is None and s["outgoing"], what="on its way")
        x.click("UndoSend"); x.wait(lambda s: s["sheet"], what="back again")
        # accepted, by a slow server: the account goes after the message
        server.smtp_refuses, server.late = False, 6.0
        x.click("SheetOk"); x.wait(lambda s: s["sheet"] is None and s["outgoing"], what="on its way again")
        remove(x)
        s = x.state()
        check("an account that is still sending stays until it is done, and it is said", len(s["accounts"]) == 2 and s["parting"] and "ending" in (s["toast"] or ""), (emails(s), s["parting"], s["toast"]))
        # meanwhile the person reads in the other account
        x.click("Folder(1, 0)"); x.wait(lambda s: s["cur"]["account"] == 1 and s["rows"] == 2)
        x.click("Row(0)"); x.wait(lambda s: s["reading"] and not s["reading"]["loading"])
        s = x.wait(lambda s: len(s["accounts"]) == 1, timeout=40, what="account removed")
        check("the message left, with its copy in Sent", len(server.sent) == 1 and subjects(server.box["Sent"]) == ["Refused"], (len(server.sent), subjects(server.box["Sent"])))
        check("what was being read stays open", s["cur"] == {"account": 0, "folder": "INBOX"} and s["reading"] and s["reading"]["subject"] == "Message 3" and s["rows"] == 2 and emails(s) == ["joe@example.test"], (s["cur"], s["reading"], emails(s)))
        folders, file = kept(x)
        check("nothing of the removed account stays on this PC", "sam@" not in file and not [d for d in folders if d.startswith("unsent")] and len(folders) == 1, (folders, file))
        x.click("Flag"); time.sleep(1)
        check("and the open message is still the one of its account", "\\Flagged" in other.box["INBOX"].messages[1].flags, other.box["INBOX"].messages[1].flags)
        # nothing on its way: at once
        remove(x, "joe@example.test")
        s = x.wait(lambda s: not s["accounts"], what="removed at once")
        check("an account that owes nothing goes at once", s["cur"] is None and kept(x)[0] == [], kept(x))
    finally:
        end(x)
    # the window is closed while the message leaves: the message goes, then the account, then the program
    server.late, server.sent[:], server.box["Sent"].messages[:] = 5.0, [], []
    x = Mail(port=47902, profile="prof-remove2", undo_send=10)
    try:
        x.add_account(server, 1)
        write(x, "Last one")
        x.wait(lambda s: s["sheet"] is None and s["outgoing"], what="on its way")
        remove(x)
        x.wait(lambda s: s["parting"], what="waiting")
        x.cmd("close")
        x.p.wait(timeout=60)
        check("closed at once, the message still leaves and the account is gone", len(server.sent) == 1 and subjects(server.box["Sent"]) == ["Last one"] and kept(x)[0] == [] and "sam@" not in kept(x)[1], (len(server.sent), kept(x)))
    finally:
        end(x)
    server.stop(); other.stop()

if "people" in PARTS:
    server = FakeMail(idle=False)
    del server.box["Sent"]
    photo = "/9j/4AAQSkZJRgABAQ=="
    server.box["INBOX"].add('From: "Dupont, Jean" <jean@example.test>\nTo: sam@example.test, Undisclosed <list>, "Roux; Eve" <eve@example.test>\nCc: bob@example.test\nSubject: Photo\n'
                            "Date: Tue, 10 Nov 2026 10:00:00 +0000\nMessage-ID: <p1@example.test>\nMIME-Version: 1.0\nContent-Type: multipart/mixed; boundary=b\n\n"
                            "--b\nContent-Type: text/plain; charset=utf-8\n\nBefore\n--b\nContent-Type: image/jpeg\nContent-Disposition: inline\nContent-Transfer-Encoding: base64\n\n" + photo +
                            "\n--b\nContent-Type: text/plain; charset=utf-8\n\nAfter\n--b--\n")
    x = Mail(port=47903, profile="prof-people")
    try:
        x.add_account(server, 1)
        x.click("Row(0)"); s = x.wait(lambda s: s["reading"] and not s["reading"]["loading"])
        check("a photo in the middle of the text is among the attachments", [a["name"] for a in s["reading"]["attachments"]] == ["attachment.jpg"] and "Before" in s["reading"]["text"] and "After" in s["reading"]["text"], s["reading"])
        x.click("Forward")
        s = x.wait(lambda s: s["sheet"] and s["sheet"]["kind"] == "compose")
        check("and goes with the message when it is forwarded", s["sheet"]["files"] == [["attachment.jpg", 13]], s["sheet"]["files"])
        x.click("SheetCancel"); x.wait(lambda s: s["sheet"] is None)
        x.click("ReplyAll")
        s = x.wait(lambda s: s["sheet"] and s["sheet"]["kind"] == "compose")
        check("the answer to all goes to everyone who has an address", s["sheet"]["fields"][:2] == ['"Dupont, Jean" <jean@example.test>, eve@example.test', "bob@example.test"], s["sheet"]["fields"][:2])
        x.click("SheetOk")
        s = x.wait(lambda s: s["sheet"] is None and server.sent and s["toast"], timeout=40, what="sent")
        check("a name with a comma is one person", sorted(server.sent[0][1]) == ["bob@example.test", "eve@example.test", "jean@example.test"], server.sent[0][1])
        s = x.wait(lambda s: "no Sent folder" in (s["toast"] or ""), what="no copy")
        check("a server without a Sent folder: it is said that no copy was kept", True)
        # the same person, known by now, proposed while typing
        x.click("New"); x.wait(lambda s: s["sheet"] and s["sheet"]["kind"] == "compose")
        x.edit('bob@example.test, "Dup')
        s = x.wait(lambda s: s["suggest"], what="suggestion")
        x.editkey(VK["ENTER"])
        s = x.state()
        check("a proposed person is written whole, after the ones before", s["sheet"]["fields"][0] == 'bob@example.test, "Dupont, Jean" <jean@example.test>, ', s["sheet"]["fields"][0])
        x.field(2, "Known"); x.click("SheetOk")
        x.wait(lambda s: s["sheet"] is None and len(server.sent) == 2, timeout=40, what="sent again")
        check("and gets the message", sorted(server.sent[1][1]) == ["bob@example.test", "jean@example.test"], server.sent[1][1])
    finally:
        end(x)
        server.stop()

if "mailbox" in PARTS:
    # an account set to another mailbox, whose messages have the same numbers
    server, other = FakeMail(idle=False), FakeMail(user="joe@example.test", idle=False)
    for k in (1, 2, 3):
        server.box["INBOX"].add(raw(k, text="Old")); other.box["INBOX"].add(raw(k + 10, text="Fresh"))
    x = Mail(port=47904, profile="prof-mailbox", undo_move=10)
    try:
        x.add_account(server, 3)
        for r in range(3):
            x.click("Row(%d)" % r); x.wait(lambda s: s["reading"] and not s["reading"]["loading"] and idle(s))
        x.wait(idle); before = len(server.commands)
        x.setting("Account settings: sam@example.test…"); x.wait(lambda s: s["sheet"], what="settings")
        x.field(0, "Samuel"); x.click("SheetOk")
        s = x.wait(lambda s: s["sheet"] is None and idle(s) and any("FLAGS)" in c for c in server.commands[before:]), what="saved"); time.sleep(0.5)
        check("another name: nothing is downloaded again", x.state()["rows"] == 3 and not [c for c in server.commands[before:] if "RFC822.SIZE" in c], server.commands[before:])
        x.click("Row(0)"); x.wait(lambda s: s["reading"] and not s["reading"]["loading"]); x.key(VK["DELETE"]); x.wait(lambda s: s["rows"] == 2 and s["undoable"])
        x.setting("Account settings: sam@example.test…"); x.wait(lambda s: s["sheet"], what="settings")
        x.field(1, "joe@example.test"); x.field(2, "pw-test")
        x.field(3, "127.0.0.1:%d" % other.imap_port); x.field(4, "127.0.0.1:%d" % other.smtp_port); x.click("SheetOk")
        s = x.wait(lambda s: s["sheet"] is None and idle(s) and s["rows"] == 3, what="the other mailbox")
        check("another mailbox: its own messages are listed", [m["subject"] for m in s["messages"]] == ["Message 13", "Message 12", "Message 11"], s["messages"])
        x.click("Row(2)"); s = x.wait(lambda s: s["reading"] and not s["reading"]["loading"])
        check("with their own text", s["reading"]["text"].strip() == "Fresh 11", s["reading"]["text"])
        time.sleep(11)
        check("and what was deleted a moment before in the former one touches none of them", len(other.box["INBOX"].messages) == 3 and x.state()["rows"] == 3 and x.state()["leaving"] == [], len(other.box["INBOX"].messages))
    finally:
        end(x)
        server.stop(); other.stop()

if "focus" in PARTS:
    class ThreadInfo(ctypes.Structure):
        _fields_ = [("size", wintypes.DWORD), ("flags", wintypes.DWORD)] + [(n, wintypes.HWND) for n in ("active", "focus", "capture", "menu", "move", "caret")] + [("rect", wintypes.RECT)]
    WM_ACTIVATE, WM_KEYDOWN, WM_DOWN, WM_UP = 0x6, 0x100, 0x201, 0x202
    server = FakeMail(idle=False)
    server.box["INBOX"].add(raw(1))
    note = os.path.join(OUT, "focus note.txt")
    open(note, "w").write("hello")
    x = Mail(port=47905, profile="prof-focus", env={"PLUME_TEST_FILES": note})
    try:
        x.add_account(server, 1)
        h = window_of(x.p.pid)
        client = wintypes.RECT(); U32.GetClientRect(h, ctypes.byref(client))
        # (a unit of the layout as this program sees the window: 1 when Windows scales for it, the scale of the screen if not)
        scale = client.right / x.state()["lay"]["w"]

        def focus():
            x.state()   # (the messages before it are read)
            i = ThreadInfo(); i.size = ctypes.sizeof(i)
            U32.GetGUIThreadInfo(U32.GetWindowThreadProcessId(h, None), ctypes.byref(i))
            return "window" if i.focus == h else class_of(i.focus) if i.focus else None

        def press(px, py):
            at = int(py * scale) << 16 | int(px * scale)
            U32.PostMessageW(h, WM_DOWN, 1, at); U32.PostMessageW(h, WM_UP, 0, at)

        x.click("New"); x.wait(lambda s: s["sheet"] and s["sheet"]["kind"] == "compose", what="new message")
        x.edit("ann@example.test"); x.field(3, "Words")
        field = focus()
        check("the open field has the keyboard", field not in (None, "window"), field)
        card = next(i["rect"] for i in x.cmd("hits") if i["id"] == "SheetCard")
        press(card[0] + 8, card[1] + 8)
        check("a click on the card leaves it the keyboard", focus() == field, focus())
        press(8, x.state()["lay"]["h"] - 8)
        check("and one beside it", focus() == field, focus())
        button = next(i["rect"] for i in x.cmd("hits") if i["id"] == "Attach")
        press(button[0] + 20, button[1] + 10)
        s = x.wait(lambda s: s["sheet"]["files"], what="attached")
        check("a file attached: the field still has it", s["sheet"]["files"] == [["focus note.txt", 5]] and focus() == field, (s["sheet"]["files"], focus()))
        # Alt+Tab away and back
        U32.SendMessageW(h, WM_ACTIVATE, 0, 0); U32.SendMessageW(h, WM_ACTIVATE, 1, 0)
        check("back from another window, the field has the keyboard", focus() == field, focus())
        U32.PostMessageW(h, WM_KEYDOWN, VK["ENTER"], 0)
        s = x.state(); time.sleep(0.5)
        check("Enter without a field does not send the message, and gives the field the keyboard", s["sheet"] and not s["sheet"]["sending"] and not server.sent and focus() == field, (s["sheet"], focus()))
        x.key(VK["ENTER"], ctrl=True)
        x.wait(lambda s: s["sheet"] is None and server.sent, timeout=30, what="sent")
        check("Ctrl+Enter does", len(server.sent) == 1)
        # a question still answers to Enter
        x.setting("Remove sam@example.test…"); x.wait(lambda s: s["sheet"] and s["sheet"]["kind"] == "confirm", what="question")
        x.key(VK["ENTER"])
        check("Enter still answers a question", x.wait(lambda s: not s["accounts"], what="removed")["accounts"] == [])
    finally:
        end(x)
        server.stop()

if "files" in PARTS:
    server = FakeMail(idle=False)
    letter = ("From: Ann <ann@example.test>\nTo: bob@example.test\nSubject: %s\nDate: Tue, 10 Nov 2026 10:00:00 +0000\nMessage-ID: <%s@example.test>\nMIME-Version: 1.0\n"
              "Content-Type: multipart/mixed; boundary=b\n\n--b\nContent-Type: text/plain\n\nWords\n--b\nContent-Type: application/pdf\nContent-Disposition: attachment; filename=\"plan.pdf\"\n\nPDF\n--b--\n")
    server.box["INBOX"].add(letter % ("Letter", "l1"))
    server.box["Drafts"].add(letter % ("Unfinished", "d1"), {"\\Draft", "\\Seen"})
    slow = [os.path.join(OUT, n) for n in ("slow one.txt", "slow two.txt")]
    for path in slow:
        open(path, "w").write(os.path.basename(path))
    names = [os.path.basename(p) for p in slow]
    x = Mail(port=47906, profile="prof-files", env={"PLUME_TEST_FILES": os.pathsep.join(slow), "PLUME_MAIL_TEST_SLOW_READ": "3000"})

    def forget_text():
        """The messages kept on this PC cannot be read any more (a full disk, another program)."""
        for folder, _, files in os.walk(x.profile):
            for f in files:
                if f.endswith(".eml"):
                    os.remove(os.path.join(folder, f))

    try:
        x.add_account(server, 1)
        # a draft and a letter whose kept text cannot be read
        drafts = [f["label"] for f in x.state()["accounts"][0]["folders"]].index("Drafts")
        x.click("Folder(0, %d)" % drafts); x.wait(lambda s: s["cur"]["folder"] == "Drafts" and s["rows"] == 1 and idle(s))
        x.click("Row(0)"); x.wait(lambda s: s["reading"] and not s["reading"]["loading"] and idle(s)); forget_text()
        x.click("EditDraft"); s = x.state()
        check("a draft whose file cannot be read is not opened without it", s["sheet"] is None and s["toast"] == "“plan.pdf” could not be read.", (s["sheet"], s["toast"]))
        x.click("Row(0)"); x.wait(lambda s: s["reading"] and not s["reading"]["loading"] and idle(s))
        x.click("EditDraft"); s = x.wait(lambda s: s["sheet"], what="draft")
        check("read again, it opens with it", s["sheet"]["files"] == [["plan.pdf", 3]] and not s["sheet"]["error"], s["sheet"])
        x.click("SheetCancel"); x.wait(lambda s: s["sheet"] is None)
        check("and stays on the server", subjects(server.box["Drafts"]) == ["Unfinished"])
        x.click("Folder(0, 0)"); x.wait(lambda s: s["cur"]["folder"] == "INBOX" and s["rows"] == 1 and idle(s))
        x.click("Row(0)"); x.wait(lambda s: s["reading"] and not s["reading"]["loading"] and idle(s)); forget_text()
        x.click("Forward"); s = x.wait(lambda s: s["sheet"], what="forward")
        check("forwarded without its file, the message says which one is missing", s["sheet"]["files"] == [] and s["sheet"]["error"] == "“plan.pdf” could not be read.", s["sheet"])
        x.click("SheetCancel"); x.wait(lambda s: s["sheet"] is None)
        # files that take their time
        x.click("New"); x.wait(lambda s: s["sheet"], what="new message")
        x.edit("ann@example.test"); x.field(2, "Slow")
        x.click("Attach")
        s = x.wait(lambda s: s["sheet"]["arriving"], what="files on their way")
        t0 = time.time()
        for _ in range(10):
            x.state()
        time.sleep(0.2)
        ids = [i["id"] for i in x.cmd("hits")]
        check("the window answers while they are read, and says so", time.time() - t0 < 1.5 and s["sheet"]["arriving"] == names, (time.time() - t0, s["sheet"]["arriving"]))
        check("nothing leaves meanwhile", not {"SheetOk", "SaveDraft", "Attach"} & set(ids) and "SheetCancel" in ids, ids)
        if os.environ.get("MAIL_SHOTS"):
            x.shot("mail-arriving")
        x.key(VK["ENTER"], ctrl=True)
        check("not even with Ctrl+Enter", x.state()["sheet"] and not x.state()["sheet"]["sending"])
        s = x.wait(lambda s: s["sheet"]["files"], what="files")
        check("they are attached, in order", s["sheet"]["files"] == [[n, len(n)] for n in names] and not s["sheet"]["arriving"], s["sheet"]["files"])
        x.click("Attach"); x.wait(lambda s: s["sheet"]["arriving"], what="files on their way")
        x.click("SheetCancel"); s = x.state()
        check("Cancel stops waiting, and says what is not there", s["sheet"] and not s["sheet"]["arriving"] and s["sheet"]["error"] == " ".join("“%s” could not be read." % n for n in names) and not s["sheet"]["saving"], s["sheet"])
        time.sleep(3.5)
        check("they do not come later", len(x.state()["sheet"]["files"]) == 2)
        x.click("Attach"); x.wait(lambda s: s["sheet"]["arriving"], what="files on their way")
    finally:
        end(x)
    x = Mail(port=47907, profile="prof-files", fresh=False)
    try:
        s = x.wait(lambda s: s["sheet"], what="message back")
        check("the window closed meanwhile: the message is back, and says what it misses", len(s["sheet"]["files"]) == 2 and names[0] in (s["sheet"]["error"] or "") and names[1] in s["sheet"]["error"], s["sheet"])
        x.click("SheetOk"); x.wait(lambda s: s["sheet"] is None and server.sent, timeout=30, what="sent")
        check("it leaves", len(server.sent) == 1)
    finally:
        end(x)
        server.stop()

if "back" in PARTS:
    server = FakeMail(idle=False)
    server.box["INBOX"].add(raw(1))
    x = Mail(port=47908, profile="prof-back", undo_send=10)
    unsent = os.path.join(x.profile, "unsent", "message.json")
    kept_dirs = lambda: sorted(d for d in os.listdir(x.profile) if d.startswith("unsent"))
    try:
        x.add_account(server, 1)
        # a link fills in a message; it is sent as it is, then undone
        env = dict(os.environ, PLUME_MAIL_NOACTIVATE="1", PLUME_MAIL_PROFILE=x.profile, PLUME_MAIL_TEST_PORT="47991")
        subprocess.run([EXE, "mailto:bob@example.test?subject=Link&body=From%20a%20link"], env=env, timeout=20)
        x.wait(lambda s: s["sheet"], what="link")
        x.click("SheetOk"); x.wait(lambda s: s["sheet"] is None and s["outgoing"], what="on its way")
        x.click("UndoSend"); s = x.wait(lambda s: s["sheet"], what="undone")
        check("a message filled in by a link, sent then undone, is kept on this PC", s["sheet"]["fields"][2] == "Link" and os.path.exists(unsent), kept_dirs())
        x.click("SheetCancel"); x.wait(lambda s: s["sheet"] is None, timeout=30, what="closed")
        check("and closing it makes a draft of it", subjects(server.box["Drafts"]) == ["Link"] and kept_dirs() == [], (subjects(server.box["Drafts"]), kept_dirs()))
        subprocess.run([EXE, "mailto:bob@example.test?subject=Again"], env=env, timeout=20)
        x.wait(lambda s: s["sheet"], what="link"); x.click("SheetCancel"); s = x.wait(lambda s: s["sheet"] is None)
        check("one that was never sent keeps nothing", len(server.box["Drafts"].messages) == 1 and kept_dirs() == [], kept_dirs())
        x.click("New"); x.wait(lambda s: s["sheet"], what="new message"); x.edit("ann@example.test"); x.field(2, "First words")
        x.cmd("end_session")
    finally:
        x.p.kill(); x.p.wait()
    # what was kept cannot be read at the next start
    lock = held(unsent)
    x = Mail(port=47909, profile="prof-back", fresh=False)
    try:
        s = x.wait(idle)
        check("an unfinished message that cannot be read is noted as such", s["unread_kept"] and s["sheet"] is None, s["sheet"])
        x.click("New"); x.wait(lambda s: s["sheet"], what="new message"); x.click("SheetCancel"); x.wait(lambda s: s["sheet"] is None)
        check("closing a dialog does not erase it", os.path.exists(unsent))
        x.click("New"); x.wait(lambda s: s["sheet"], what="new message"); x.edit("ann@example.test"); x.field(2, "Second words")
        x.cmd("end_session")
        check("nothing takes its place, and it is said", "Not saved" in (x.state()["toast"] or ""), x.state()["toast"])
        K32.CloseHandle(lock)
        x.cmd("end_session")
        check("once it is free, both are kept", kept_dirs() == ["unsent", "unsent-1"] and "First words" in open(os.path.join(x.profile, "unsent-1", "message.json"), encoding="utf-8").read() and "Second words" in open(unsent, encoding="utf-8").read(), kept_dirs())
    finally:
        x.p.kill(); x.p.wait()
    x = Mail(port=47910, profile="prof-back", fresh=False)
    try:
        s = x.wait(lambda s: s["sheet"], what="message back")
        check("at the next start the last one is back", s["sheet"]["fields"][2] == "Second words", s["sheet"])
        x.click("SheetCancel"); s = x.wait(lambda s: s["sheet"] and s["sheet"]["fields"][2] == "First words", timeout=30, what="the other one")
        x.click("SheetCancel"); x.wait(lambda s: s["sheet"] is None, timeout=30, what="closed")
        check("then the other one, and nothing stays behind", subjects(server.box["Drafts"]) == ["Link", "Second words", "First words"] and kept_dirs() == [], (subjects(server.box["Drafts"]), kept_dirs()))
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
    lock = held(path)
    x = Mail(port=47894, profile="prof-acc", fresh=False)
    try:
        time.sleep(1)
        s = x.state()
        check("a held accounts file is not taken for no account", s["no_accounts"] and s["sheet"] is None and s["accounts"] == [], (s["no_accounts"], s["sheet"]))
        if os.environ.get("MAIL_SHOTS"):
            x.shot("mail-accounts-held")
        x.click("AddAccount")
        check("and no account can be written over it", x.state()["sheet"] is None and "still on this PC" in (x.state()["toast"] or ""), x.state()["toast"])
        K32.CloseHandle(lock)
        s = x.wait(lambda s: s["accounts"], timeout=20, what="accounts read at last")
        check("once it is free the accounts are there", [a["email"] for a in s["accounts"]] == ["sam@example.test"] and not s["no_accounts"])
        check("the file has not changed", open(path, "rb").read() == before)
        # the same for writing: a signature while the file is held
        x.wait(idle)
        lock = K32.CreateFileW(path, 0x80000000, 1, None, 3, 0, None)
        x.cmd("page", page="settings"); time.sleep(0.1); x.click("AccountSign(0)")
        x.wait(lambda s: s["sheet"] and s["sheet"]["kind"] == "signature"); x.edit("Sam S."); x.click("SheetOk")
        s = x.state()
        check("a signature that could not be written is not said to be saved", "Not saved" in (s["toast"] or ""), s["toast"])
        K32.CloseHandle(lock)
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

if "notices" in PARTS:
    # a message refused while the window is not in front of the person
    server = FakeMail(idle=False)
    server.box["INBOX"].add(raw(1))
    x = Mail(port=47911, profile="prof-refused", undo_send=5, settings={"tray": True, "notices": False})
    try:
        x.add_account(server, 1)
        server.smtp_refuses = True
        write(x, "Refused"); x.wait(lambda s: s["sheet"] is None and s["outgoing"], what="on its way")
        x.cmd("close"); s = x.wait(lambda s: not s["shown_window"], what="hidden")
        s = x.wait(lambda s: s["told"], timeout=40, what="a notice")
        check("refused while the window is hidden near the clock: it is told, with the reason", len(s["told"]) == 1 and s["told"][0][0] == "Message not sent" and len(s["told"][0][1]) > 20 and "Refused" not in str(s["told"]) and s["icon"], s["told"])
        x.cmd("notice"); s = x.wait(lambda s: s["shown_window"], what="window back")
        check("a click brings the window back, with the message", s["sheet"] and s["sheet"]["fields"][2] == "Refused" and s["sheet"]["error"], s["sheet"])
        x.cmd("active", on=True)
        x.click("SheetOk"); x.wait(lambda s: s["sheet"] is None, what="on its way again")
        s = x.wait(lambda s: s["sheet"], timeout=40, what="refused again")
        check("nothing while the window is in front", len(s["told"]) == 1, s["told"])
        x.cmd("quit")   # (the message is kept)
        x.p.wait(timeout=30)
    finally:
        end(x)
    server.smtp_refuses = False
    x = Mail(port=47912, profile="prof-refused2", settings={"notice_names": False})
    try:
        x.add_account(server, 1)
        server.smtp_refuses = True
        x.cmd("active", on=False)
        write(x, "At once")
        s = x.wait(lambda s: s["sheet"] and s["sheet"]["error"], timeout=40, what="refused")
        check("without a delay, the window behind another one: told too, without a name", s["told"] == [["Message not sent", "sam@example.test"]], s["told"])
        x.cmd("active", on=True); s = x.state()
        check("seen, the icon goes away", not s["icon"] and s["sheet"]["fields"][2] == "At once", s["icon"])
        # the server hangs up instead of saying that it took it
        server.smtp_refuses, server.cut_at_end = False, True
        x.cmd("active", on=False); x.click("SheetOk")
        s = x.wait(lambda s: len(s["told"]) == 2, timeout=40, what="a doubt")
        check("one that may have left is not said to be refused", s["told"][1][0] == "Plume Mail" and "may have been sent" in s["told"][1][1] and s["sheet"]["doubt"], s["told"])
    finally:
        end(x)
        server.stop()

if "handover" in PARTS:
    # another start hands over to a window that has been asked to close and has not read it yet: it must answer no
    # (a yes would end both), and a window that stays must answer yes
    class CopyData(ctypes.Structure):
        _fields_ = [("kind", ctypes.c_size_t), ("size", wintypes.DWORD), ("text", ctypes.c_char_p)]
    U32.SendMessageTimeoutW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, ctypes.c_void_p, wintypes.UINT, wintypes.UINT, ctypes.POINTER(ctypes.c_size_t)]
    WM_CLOSE, WM_COPYDATA = 0x10, 0x4A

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
    port = base = 47898 + int(os.environ.get("MAIL_PORT_SHIFT") or 0)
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
            other = base + (port - base + 1 + k % 2) % 8   # (a few ports only: further ones belong to other tests)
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
