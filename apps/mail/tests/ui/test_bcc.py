"""Bcc (blind copy) from end to end against the fake mail server.

What is checked: the Bcc field sits between Cc and Subject (Tab order too), a badly written Bcc address stops the
message before anything leaves, the Bcc people receive the message (RCPT TO) while their addresses appear nowhere in
what the recipients get, the copy in Sent and a draft kept on the server remember the Bcc, a draft reopens
with it, a mailto: link never fills it, and it survives the window closing (a message kept by an older version too).

Run (after `cargo build -p plume-mail --features test-hook`, with MAIL_EXE pointing at the built exe):
    python test_bcc.py
"""
import email
from email import policy

from mail import *
from fake_server import FakeMail

PORT = int(os.environ.get("MAIL_BCC_PORT", "48810"))
HELLO = """From: Bob <bob@example.test>
To: sam@example.test
Subject: Hello
Date: Tue, 10 Nov 2026 11:30:00 -0500
Message-ID: <m1@example.test>

Hi.
"""

check = Checks()
server = FakeMail()
server.box["INBOX"].add(HELLO, {"\\Seen"})
x = Mail(port=PORT, profile="prof-bcc")
try:
    x.wait(lambda s: s["sheet"], what="account dialog")
    x.field(0, "Sam")
    x.field(1, "sam@example.test")
    x.field(2, "pw-test")
    x.field(3, "127.0.0.1:%d" % server.imap_port)
    x.field(4, "127.0.0.1:%d" % server.smtp_port)
    x.click("SheetOk")
    x.wait(lambda s: s["sheet"] is None and s["rows"] == 1 and all(a["idle"] for a in s["accounts"]), timeout=30, what="account added")

    # -- a new message: Bcc empty, between Cc and Subject
    x.click("New")
    s = x.wait(lambda s: s["sheet"] and s["sheet"]["kind"] == "compose", what="new message")
    check("a new message has an empty Bcc", s["sheet"].get("bcc") == "" and s["sheet"]["fields"] == ["", "", "", ""], s["sheet"])
    hits = [h["id"] for h in x.cmd("hits")]
    check("the Bcc field can be clicked", "Field(4)" in hits, hits)
    x.edit("Ann <ann@example.test>")
    x.editkey(VK["TAB"])
    check("Tab: To, then Cc", x.state()["edit"] == "Field(1)", x.state()["edit"])
    x.edit("carl@example.test")
    x.editkey(VK["TAB"])
    check("Tab: Cc, then Bcc", x.state()["edit"] == "Field(4)", x.state()["edit"])
    x.edit("oops")
    x.editkey(VK["TAB"])
    check("Tab: Bcc, then Subject", x.state()["edit"] == "Field(2)", x.state()["edit"])
    x.edit("Plans")
    x.editkey(VK["TAB"], shift=True)
    check("Shift+Tab: Subject, back to Bcc", x.state()["edit"] == "Field(4)", x.state()["edit"])
    x.field(3, "See you.")
    # -- a badly written Bcc address: nothing leaves
    x.click("SheetOk")
    s = x.state()
    check("a badly written Bcc address is refused before anything is sent", "Bcc" in (s["sheet"]["error"] or "") and not s["sheet"]["sending"] and server.sent == [], s["sheet"])
    x.shot("bcc-compose-error")
    # -- a badly written Cc address: the error names the Cc line, not the To line
    x.field(1, "carl@example.test, oops")
    x.field(4, "Secret Person <secret@example.test>; hidden@example.test")
    x.click("SheetOk")
    s = x.state()
    check("a badly written Cc address names the Cc line", "Cc" in (s["sheet"]["error"] or "") and "To" not in (s["sheet"]["error"] or "") and server.sent == [], s["sheet"]["error"])
    x.field(1, "carl@example.test")
    x.click("SheetOk")
    s = x.wait(lambda s: s["sheet"] is None and len(server.sent) == 1, timeout=20, what="sent")
    sender, rcpt, raw = server.sent[0]
    check("the Bcc people receive it, with To and Cc", sorted(rcpt) == sorted(["ann@example.test", "carl@example.test", "secret@example.test", "hidden@example.test"]), rcpt)
    text = raw.decode("ascii", "replace") if isinstance(raw, bytes) else raw
    check("their addresses appear nowhere in what the recipients get", "secret@" not in text and "hidden@" not in text and "Secret Person" not in text and "bcc" not in text.lower(), text[:600])
    m = email.message_from_bytes(raw if isinstance(raw, bytes) else raw.encode(), policy=policy.default)
    check("To and Cc are there", "ann@example.test" in str(m["To"]) and "carl@example.test" in str(m["Cc"]), (m["To"], m["Cc"]))
    x.wait(lambda s: len(server.box["Sent"].messages) == 1, what="copy in Sent")
    kept = email.message_from_bytes(server.box["Sent"].messages[0].raw, policy=policy.default)
    check("the copy in Sent remembers the Bcc, same message", "secret@example.test" in str(kept["Bcc"]) and "hidden@example.test" in str(kept["Bcc"]) and kept["Message-ID"] == m["Message-ID"], (kept["Bcc"], kept["Message-ID"], m["Message-ID"]))

    # -- a draft keeps its Bcc and reopens with it
    x.click("New")
    x.wait(lambda s: s["sheet"] and s["sheet"]["kind"] == "compose", what="second message")
    x.edit("ann@example.test")
    x.field(4, "dana@example.test")
    x.field(2, "Later")
    x.key(VK["ESC"])
    s = x.wait(lambda s: s["sheet"] is None and len(server.box["Drafts"].messages) == 1, what="draft saved")
    d = email.message_from_bytes(server.box["Drafts"].messages[0].raw, policy=policy.default)
    check("the draft on the server keeps the Bcc", "dana@example.test" in str(d["Bcc"]) and len(server.sent) == 1, d["Bcc"])
    drafts = [i for i, f in enumerate(x.state()["accounts"][0]["folders"]) if f["name"] == "Drafts"]
    x.click("Folder(0, %d)" % drafts[0])
    x.wait(lambda s: s["cur"]["folder"] == "Drafts" and s["rows"] == 1, what="Drafts folder")
    x.click("Row(0)")
    x.wait(lambda s: s["reading"] and not s["reading"]["loading"], what="the draft")
    x.click("EditDraft")
    s = x.wait(lambda s: s["sheet"] and s["sheet"]["kind"] == "compose", what="draft reopened")
    check("the draft reopens with its Bcc", s["sheet"].get("bcc") == "dana@example.test" and s["sheet"]["fields"][2] == "Later", s["sheet"])
    x.click("SheetOk")
    s = x.wait(lambda s: s["sheet"] is None and len(server.sent) == 2, timeout=20, what="draft sent")
    sender, rcpt, raw = server.sent[1]
    check("sent from the draft: Bcc receives it, and is not in it", "dana@example.test" in rcpt and b"dana@" not in (raw if isinstance(raw, bytes) else raw.encode()), (rcpt, raw[:300]))

    # -- a mailto: link never fills the Bcc: someone else would have chosen it
    env = dict(os.environ, PLUME_MAIL_NOACTIVATE="1", PLUME_MAIL_PROFILE=x.profile, PLUME_MAIL_TEST_SECURITY="plain")
    env.pop("PLUME_MAIL_TEST_PORT", None)
    second = subprocess.run([EXE, "mailto:ann@example.test?subject=Hi&bcc=evil@evil.test"], env=env, timeout=15)
    s = x.wait(lambda s: s["sheet"] and s["sheet"]["kind"] == "compose", what="mailto")
    check("a mailto: link never fills the Bcc", second.returncode == 0 and s["sheet"]["fields"][0] == "ann@example.test" and s["sheet"].get("bcc") == "", s["sheet"])
    # -- the window closes in the middle of a message: its Bcc is kept on this PC too
    x.field(4, "eve@example.test")
    x.field(3, "Unfinished")
finally:
    x.close()
kept = os.path.join(x.profile, "unsent", "message.json")
saved = json.load(open(kept, encoding="utf-8")) if os.path.exists(kept) else {}
check("closing the window keeps the Bcc on this PC", "eve@example.test" in (saved.get("fields") or []), saved)
x = Mail(port=PORT + 1, profile="prof-bcc", fresh=False)
try:
    s = x.wait(lambda s: s["sheet"], what="message back")
    check("the next launch brings it back with its Bcc", s["sheet"].get("bcc") == "eve@example.test" and s["sheet"]["fields"][3] == "Unfinished", s["sheet"])
finally:
    x.close()
# -- a message kept by a version before the Bcc field (four fields) still comes back
old = dict(saved, fields=(saved.get("fields") or ["", "", "", "", ""])[:4], sending=False, draft=None)
with open(kept, "w", encoding="utf-8") as f:
    json.dump(old, f)
x = Mail(port=PORT + 2, profile="prof-bcc", fresh=False)
try:
    s = x.wait(lambda s: s["sheet"], what="old message back")
    check("a message kept before the Bcc field comes back, Bcc empty", s["sheet"].get("bcc") == "" and s["sheet"]["fields"][0] == "ann@example.test" and s["sheet"]["fields"][3] == "Unfinished", s["sheet"])
finally:
    x.close()
    server.stop()
check.done()
