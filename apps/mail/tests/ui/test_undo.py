"""What Plume Mail 2 added, from end to end against the fake mail server.

Undo send: a sent message waits a few seconds on this PC; Undo (or Ctrl+Z) brings it back as it was, nothing has left; the
window closed during the wait still sends it; a refusal brings it back with the reason; a program killed during the wait
does not lose it. Then filing a message (Archive, Move to…) with its menu and without opening it, the star of a row, the
first words of messages in the list (only from what is already on this PC), quoted text folded.

Run (after `cargo build --profile fast -p plume-mail --features test-hook`): python test_undo.py
"""
from mail import *
from fake_server import FakeMail, Mailbox

HELLO = """From: Bob <bob@example.test>
To: sam@example.test
Subject: Hello
Date: Tue, 10 Nov 2026 11:30:00 -0500
Message-ID: <m1@example.test>

The hall is free on Friday.

On Monday, Sam wrote:
> Is the hall free?
> I need it on Friday.
"""
OTHER = HELLO.replace("Hello", "Second").replace("m1@", "m2@").replace("11:30", "12:30")

check = Checks()
server = FakeMail(idle=False)
server.box["Archive"] = Mailbox("\\Archive")
server.box["INBOX"].add(HELLO, {"\\Seen"})
server.box["INBOX"].add(OTHER)


def idle(s):
    return all(a["idle"] for a in s["accounts"])


def write(x, subject, to="ann@example.test"):
    x.click("New")
    x.wait(lambda s: s["sheet"] and s["sheet"]["kind"] == "compose", what="new message")
    x.edit(to); x.field(2, subject); x.field(3, "Text of " + subject)
    x.click("SheetOk")


x = Mail(port=47881, profile="prof-undo", undo_send=5)
try:
    x.wait(lambda s: s["sheet"], what="account dialog")
    x.field(0, "Sam"); x.field(1, "sam@example.test"); x.field(2, "pw-test")
    x.field(3, "127.0.0.1:%d" % server.imap_port); x.field(4, "127.0.0.1:%d" % server.smtp_port)
    x.click("SheetOk")
    s = x.wait(lambda s: s["sheet"] is None and s["rows"] == 2 and idle(s), timeout=60, what="account added")
    # ── first words: nothing is downloaded for them
    check("the first words of messages never read are not known, and nothing is asked for them", not s["previews"] and not any("BODY.PEEK[]" in c for c in server.commands), (s["previews"], server.commands[-5:]))
    x.click("Row(1)")
    s = x.wait(lambda s: s["reading"] and not s["reading"]["loading"] and s["previews"], what="message read")
    check("once read, its first words are in the list, without what it quotes", s["previews"] == {"1": "The hall is free on Friday."}, s["previews"])
    check("its quoted text is folded, with the line that announces it", s["quotes"] == [[2, 5, False]], s["quotes"])
    time.sleep(0.1); x.click("Quote(0)")
    check("a click shows it", x.state()["quotes"] == [[2, 5, True]], x.state()["quotes"])
    # ── undo send
    write(x, "Oops")
    s = x.wait(lambda s: s["sheet"] is None and s["outgoing"], what="waiting")
    check("a sent message waits here first", s["outgoing"] == [["Oops", True]] and server.sent == [], s["outgoing"])
    check("it is kept on this PC meanwhile", os.path.exists(os.path.join(x.profile, "unsent-1", "message.json")), os.listdir(x.profile))
    time.sleep(0.1); x.click("UndoSend")
    s = x.wait(lambda s: s["sheet"], what="message back")
    check("Undo brings it back as it was", s["sheet"]["fields"] == ["ann@example.test", "", "Oops", "Text of Oops"] and s["outgoing"] == [] and s["edit"] == "Field(3)", s["sheet"])
    time.sleep(6)
    check("nothing leaves after that", server.sent == [], server.sent)
    x.field(2, "Fixed"); x.click("SheetOk")
    x.wait(lambda s: s["outgoing"], what="waiting again")
    t0 = time.time()
    s = x.wait(lambda s: len(server.sent) == 1 and s["outgoing"] == [], timeout=30, what="sent by itself")
    check("without Undo it leaves by itself after the delay", b"Subject: Fixed" in server.sent[0][2] and time.time() - t0 > 3 and s["toast"] == "Message sent.", (s["toast"], time.time() - t0))
    check("nothing of it stays on this PC", not [d for d in os.listdir(x.profile) if d.startswith("unsent")], os.listdir(x.profile))
    write(x, "Keys"); x.wait(lambda s: s["outgoing"])
    x.key(ord("Z"), ctrl=True)
    s = x.wait(lambda s: s["sheet"], what="Ctrl+Z")
    check("Ctrl+Z does the same", s["sheet"]["fields"][2] == "Keys", s["sheet"])
    x.key(VK["ESC"]); x.wait(lambda s: s["sheet"] is None and len(server.box["Drafts"].messages) == 1, what="kept as a draft")
    check("closed then, it becomes a draft", True)
    # ── two in a row: the first leaves, the second can be undone
    write(x, "One"); x.wait(lambda s: s["outgoing"])
    write(x, "Two")
    s = x.wait(lambda s: len(server.sent) == 2, what="first of two")
    check("a second message lets the first one go", b"Subject: One" in server.sent[1][2] and x.state()["outgoing"] == [["Two", True]], x.state()["outgoing"])
    x.wait(lambda s: len(server.sent) == 3 and s["outgoing"] == [], timeout=30, what="second of two")
    # ── refused by the server: it comes back with the reason
    server.smtp_refuses = True
    write(x, "Refused")
    s = x.wait(lambda s: s["sheet"] and s["sheet"]["error"], timeout=40, what="refusal")
    check("a refusal brings the message back with the reason", s["sheet"]["fields"][2] == "Refused" and s["outgoing"] == [] and len(server.sent) == 3, s["sheet"])
    server.smtp_refuses = False
    x.click("SheetOk"); x.wait(lambda s: len(server.sent) == 4 and s["outgoing"] == [], timeout=30, what="sent at last")
    # ── filing: from a menu, without opening (and so without marking it read)
    x.click("Folder(0, 0)")
    s = x.wait(lambda s: s["rows"] == 2 and idle(s) and s["sel"] is None, what="inbox")
    time.sleep(0.1); x.cmd("mouse", type="right", id="Row(0)")
    items = x.wait(lambda s: s["menu"], what="menu of a message")["menu"]
    check("a right click offers what can be done with a message", items == ["Mark as read", "Flag", "Archive", "Move to…", "Delete"], items)
    time.sleep(0.1); x.click("Menu(3)")   # (the separation lines count: Mark, Flag, line, Archive…)
    s = x.wait(lambda s: s["rows"] == 1 and len(server.box["Archive"].messages) == 1, what="archived")
    check("Archive files it, still unread", s["reading"] is None and "\\Seen" not in server.box["Archive"].messages[0].flags, server.box["Archive"].messages[0].flags)
    check("and says where", "Archive" in (s["toast"] or ""), s["toast"])
    time.sleep(0.1); x.cmd("mouse", type="move", id="Row(0)"); time.sleep(0.1); x.click("RowFlag(0)")
    # (it shows at once; the server knows it a moment later)
    s = x.wait(lambda s: s["messages"][0]["flagged"] and "\\Flagged" in server.box["INBOX"].messages[0].flags, what="star")
    check("the star of a row flags it without opening it", s["reading"] is None and "\\Flagged" in server.box["INBOX"].messages[0].flags)
    x.click("Row(0)"); x.wait(lambda s: s["reading"] and not s["reading"]["loading"])
    time.sleep(0.1); x.menu("MoveTo", "Trash")
    x.wait(lambda s: s["rows"] == 0 and len(server.box["Trash"].messages) == 1, what="moved")
    check("Move to… files the open message in the folder chosen", True)
    # ── the setting
    x.cmd("page", page="settings"); time.sleep(0.1); x.click('Choice("undo_send", 0)'); x.cmd("page", page="mail"); time.sleep(0.1)
    write(x, "At once")
    x.wait(lambda s: s["sheet"] is None and len(server.sent) == 5, timeout=20, what="sent at once")
    check("without a delay a message leaves at once", x.state()["outgoing"] == [])
    x.cmd("page", page="settings"); time.sleep(0.1); x.click('Choice("undo_send", 3)'); x.cmd("page", page="mail"); time.sleep(0.1)
    # ── the window closed during the wait
    write(x, "Closing"); x.wait(lambda s: s["outgoing"] == [["Closing", True]])
    x.cmd("close")
    x.p.wait(timeout=30)
    check("the window closed during the wait sends it before it goes", len(server.sent) == 6 and b"Subject: Closing" in server.sent[5][2], len(server.sent))
    check("and keeps nothing of it", not [d for d in os.listdir(x.profile) if d.startswith("unsent")], os.listdir(x.profile))
finally:
    x.close()
x = Mail(port=47882, profile="prof-undo", fresh=False)
try:
    s = x.wait(lambda s: idle(s) and s["accounts"], what="next launch")
    check("the delay chosen is kept", s["undo_send"] == 20, s["undo_send"])
    write(x, "Killed"); x.wait(lambda s: s["outgoing"])
finally:
    x.p.kill(); x.p.wait()
x = Mail(port=47883, profile="prof-undo", fresh=False)
try:
    s = x.wait(lambda s: s["sheet"], what="message back after a stop")
    check("stopped during the wait, the message comes back, not sent", s["sheet"]["fields"][2] == "Killed" and not s["sheet"]["error"] and len(server.sent) == 6 and "back" in (s["toast"] or ""), (s["sheet"], s["toast"]))
    x.key(VK["ESC"]); x.wait(lambda s: s["sheet"] is None, what="kept as a draft")
finally:
    x.close()
    server.stop()
check.done()
